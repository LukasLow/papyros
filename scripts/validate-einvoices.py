#!/usr/bin/env python3
"""Validate papyros e-invoices (ZUGFeRD / Factur-X / XRechnung) without Java.

Checks every generated PDF for:
  1. PDF/A-3b & Factur-X XMP metadata, OutputIntent (GTS_PDFA1), and /AF entry
  2. Embedded CII XML extraction and Factur-X XSD schema validation (`factur-x`)
  3. Schematron business rules via `saxonche`:
     - Factur-X profile Schematron (minimum, basicwl, basic, en16931, extended)
     - Official CEN EN 16931 CII Schematron (en16931, xrechnung)
     - Official KoSIT XRechnung 3.0.2 CII Schematron (xrechnung)

Usage:
    python3 scripts/validate-einvoices.py                 # build + validate
    BUILD_ONLY=1 python3 scripts/validate-einvoices.py    # build PDFs only
    VALIDATE_ONLY=1 python3 scripts/validate-einvoices.py # validate existing PDFs

Requirements: `pip install factur-x saxonche` (and a built `papyros` CLI).
"""
from __future__ import annotations

import glob
import hashlib
import os
import subprocess
import sys
import urllib.request
import zipfile
from pathlib import Path

from lxml import etree
from pypdf import PdfReader
from saxonche import PySaxonProcessor
import facturx
from facturx.facturx import FACTURX_LEVEL2schematron

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / "target" / "einvoice-validation"
CACHE_DIR = Path(os.environ.get("EINVOICE_SCHEMA_CACHE", str(ROOT / "target" / "einvoice-schemas")))
PAPYROS = os.environ.get("PAPYROS", str(ROOT / "target" / "debug" / "papyros"))

EN16931_ZIP = (
    "en16931-cii-1.3.17.zip",
    "https://github.com/ConnectingEurope/eInvoicing-EN16931/releases/download/validation-1.3.17/en16931-cii-1.3.17.zip",
    "e5f3235824b6b38454b1d54cf3f14e01efb5b33971fbefc4e64997d0ef619e89",
    "xslt/EN16931-CII-validation.xslt",
)
XRECHNUNG_ZIP = (
    "xrechnung-3.0.2-schematron-2.6.0.zip",
    "https://github.com/itplr-kosit/xrechnung-schematron/releases/download/v2.6.0/xrechnung-3.0.2-schematron-2.6.0.zip",
    "ca5e07afd04e72cd283d581590ffff3a15f4aac9d2f40c993345d78e67ea22b4",
    "schematron/cii/XRechnung-CII-validation.xsl",
)

XML_FILENAMES = ["factur-x.xml", "zugferd-invoice.xml", "xrechnung.xml"]
EXPECTED_XMP_LEVEL = {
    "minimum": "MINIMUM",
    "basicwl": "BASIC WL",
    "basic": "BASIC",
    "en16931": "EN 16931",
    "extended": "EXTENDED",
    "xrechnung": "XRECHNUNG",
}
SVRL_NS = {"svrl": "http://purl.oclc.org/dsdl/svrl"}
XMP_NS = {
    "rdf": "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
    "pdfaid": "http://www.aiim.org/pdfa/ns/id/",
    "fx": "urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#",
}
CII_NS = {
    "rsm": "urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100",
    "ram": "urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100",
}


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def ensure_schematron(spec: tuple[str, str, str, str]) -> Path:
    zip_name, url, expected_sha, member = spec
    CACHE_DIR.mkdir(parents=True, exist_ok=True)
    zip_path = CACHE_DIR / zip_name
    extracted = CACHE_DIR / Path(member).name
    if not zip_path.exists():
        part = zip_path.with_suffix(".zip.part")
        req = urllib.request.Request(url, headers={"User-Agent": "papyros-einvoice-ci"})
        with urllib.request.urlopen(req) as resp, part.open("wb") as out:
            out.write(resp.read())
        actual = sha256_file(part)
        if actual != expected_sha:
            part.unlink(missing_ok=True)
            raise RuntimeError(f"SHA-256 mismatch for {zip_name}: got {actual}, expected {expected_sha}")
        part.replace(zip_path)
    else:
        actual = sha256_file(zip_path)
        if actual != expected_sha:
            raise RuntimeError(f"SHA-256 mismatch for cached {zip_name}: got {actual}, expected {expected_sha}")
    if not extracted.exists():
        with zipfile.ZipFile(zip_path) as zf:
            extracted.write_bytes(zf.read(member))
    return extracted


def xmp_value(xmp_root: etree._Element, local: str, ns_prefix: str) -> str | None:
    ns_uri = XMP_NS[ns_prefix]
    els = xmp_root.xpath(f".//{ns_prefix}:{local}", namespaces=XMP_NS)
    if els and els[0].text:
        return els[0].text.strip()
    attr = f"{{{ns_uri}}}{local}"
    for desc in xmp_root.xpath(".//rdf:Description", namespaces=XMP_NS):
        if attr in desc.attrib:
            return desc.attrib[attr].strip()
    return None


def check_pdf_structure(pdf_path: Path, xml_filename: str, expected_conformance: str) -> list[str]:
    errors: list[str] = []
    reader = PdfReader(str(pdf_path))
    root = reader.trailer["/Root"].get_object()

    # 1. OutputIntent (GTS_PDFA1 + ICC profile)
    intents = root.get("/OutputIntents")
    has_pdfa_intent = False
    if intents:
        for item in intents.get_object():
            obj = item.get_object()
            if str(obj.get("/S")) == "/GTS_PDFA1" and obj.get("/DestOutputProfile") is not None:
                has_pdfa_intent = True
                break
    if not has_pdfa_intent:
        errors.append("PDF/A OutputIntent (/GTS_PDFA1 with /DestOutputProfile) missing")

    # 2. Associated Files (/AF)
    af = root.get("/AF")
    has_af = False
    if af:
        for item in af.get_object():
            fs = item.get_object()
            name = str(fs.get("/UF") or fs.get("/F") or "")
            rel = str(fs.get("/AFRelationship") or "")
            if name == xml_filename and rel in ("/Alternative", "/Data", "/Source"):
                has_af = True
                break
    if not has_af:
        errors.append(f"/AF entry for {xml_filename} with valid /AFRelationship missing")

    # 3. XMP metadata (PDF/A-3b + Factur-X)
    meta = root.get("/Metadata")
    if meta is None:
        errors.append("PDF /Metadata XMP stream missing")
        return errors
    xmp_bytes = meta.get_object().get_data()
    try:
        xmp_root = etree.fromstring(xmp_bytes)
    except Exception as exc:
        errors.append(f"Invalid XMP XML: {exc}")
        return errors

    if xmp_value(xmp_root, "part", "pdfaid") != "3":
        errors.append(f"pdfaid:part expected '3', got {xmp_value(xmp_root, 'part', 'pdfaid')!r}")
    if xmp_value(xmp_root, "conformance", "pdfaid") != "B":
        errors.append(f"pdfaid:conformance expected 'B', got {xmp_value(xmp_root, 'conformance', 'pdfaid')!r}")
    if xmp_value(xmp_root, "DocumentType", "fx") != "INVOICE":
        errors.append(f"fx:DocumentType expected 'INVOICE', got {xmp_value(xmp_root, 'DocumentType', 'fx')!r}")
    if xmp_value(xmp_root, "DocumentFileName", "fx") != xml_filename:
        errors.append(
            f"fx:DocumentFileName expected {xml_filename!r}, got {xmp_value(xmp_root, 'DocumentFileName', 'fx')!r}"
        )
    if xmp_value(xmp_root, "Version", "fx") != "1.0":
        errors.append(f"fx:Version expected '1.0', got {xmp_value(xmp_root, 'Version', 'fx')!r}")
    got_level = xmp_value(xmp_root, "ConformanceLevel", "fx")
    if got_level != expected_conformance:
        errors.append(f"fx:ConformanceLevel expected {expected_conformance!r}, got {got_level!r}")

    return errors


class SchematronRunner:
    def __init__(self) -> None:
        self.proc = PySaxonProcessor(license=False)
        self.xslt = self.proc.new_xslt30_processor()
        self.cache: dict[Path, object] = {}

    def __enter__(self) -> SchematronRunner:
        return self

    def __exit__(self, *args: object) -> None:
        self.proc.__exit__(*args)

    def run(self, xslt_path: Path, xml_bytes: bytes, label: str) -> list[str]:
        exe = self.cache.get(xslt_path)
        if exe is None:
            exe = self.xslt.compile_stylesheet(stylesheet_file=str(xslt_path))
            self.cache[xslt_path] = exe
        xml_str = xml_bytes.decode("utf-8")
        doc = self.proc.parse_xml(xml_text=xml_str)
        svrl_text = exe.transform_to_string(xdm_node=doc)
        if not svrl_text:
            return [f"[{label}] empty SVRL output"]
        svrl_root = etree.fromstring(svrl_text.encode("utf-8"))
        errors: list[str] = []
        for node in svrl_root.xpath(".//svrl:failed-assert", namespaces=SVRL_NS):
            flag = (node.attrib.get("flag") or "fatal").lower()
            if flag in ("warning", "information", "notice"):
                continue
            rule_id = node.attrib.get("id", "?")
            text_nodes = node.xpath("svrl:text", namespaces=SVRL_NS)
            msg = " ".join("".join(text_nodes[0].itertext()).split()) if text_nodes else ""
            errors.append(f"[{label}:{rule_id}] {msg}")
        return errors


def facturx_schematron_path(level: str) -> Path:
    base = Path(facturx.__file__).resolve().parent / "xsd_and_schematron"
    return base / FACTURX_LEVEL2schematron[level]


def detect_guideline_id(xml_root: etree._Element) -> str:
    ids = xml_root.xpath(
        "//rsm:ExchangedDocumentContext/ram:GuidelineSpecifiedDocumentContextParameter/ram:ID",
        namespaces=CII_NS,
    )
    return ids[0].text.strip() if ids and ids[0].text else ""


def validate_pdf(
    pdf_path: Path,
    runner: SchematronRunner,
    en16931_xsl: Path,
    xrechnung_xsl: Path,
) -> list[str]:
    errors: list[str] = []
    with pdf_path.open("rb") as f:
        xml_filename, xml_bytes = facturx.get_xml_from_pdf(
            f,
            check_xsd=False,
            check_schematron=False,
            filenames=XML_FILENAMES,
        )
    if not xml_filename or not xml_bytes:
        return ["no embedded e-invoice XML (factur-x.xml / zugferd-invoice.xml / xrechnung.xml) found"]

    xml_root = etree.fromstring(xml_bytes)
    guideline = detect_guideline_id(xml_root)
    is_xrechnung = "xrechnung" in guideline.lower() or xml_filename.lower() == "xrechnung.xml"
    fx_level = facturx.get_level(xml_root, flavor="factur-x")
    expected_xmp = EXPECTED_XMP_LEVEL["xrechnung" if is_xrechnung else fx_level]

    # 1. PDF/A-3b & Factur-X XMP structure
    errors.extend(check_pdf_structure(pdf_path, xml_filename, expected_xmp))

    # 2. Factur-X XSD validation
    try:
        facturx.xml_check_xsd(xml_bytes, flavor="factur-x", level=fx_level)
    except Exception as exc:
        errors.append(f"[XSD:{fx_level}] {exc}")

    # 3. Schematron validation
    if is_xrechnung:
        errors.extend(runner.run(en16931_xsl, xml_bytes, "EN16931"))
        errors.extend(runner.run(xrechnung_xsl, xml_bytes, "XRechnung"))
    elif fx_level == "en16931":
        errors.extend(runner.run(facturx_schematron_path(fx_level), xml_bytes, f"Factur-X:{fx_level}"))
        errors.extend(runner.run(en16931_xsl, xml_bytes, "EN16931"))
    else:
        errors.extend(runner.run(facturx_schematron_path(fx_level), xml_bytes, f"Factur-X:{fx_level}"))

    return errors


def main() -> int:
    build_only = os.environ.get("BUILD_ONLY") == "1" or "--build-only" in sys.argv[1:]
    validate_only = os.environ.get("VALIDATE_ONLY") == "1" or "--validate-only" in sys.argv[1:]

    projects = sorted(Path(p) for p in glob.glob(str(ROOT / "scripts" / "einvoice-cases" / "*.papyros"))) + [
        ROOT / "examples" / "zugferd-xrechnung.papyros",
        ROOT / "examples" / "kleinunternehmer-rechnung.papyros",
    ]

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    failed = 0

    if not validate_only:
        for proj in projects:
            name = proj.stem
            pdf = OUT_DIR / f"{name}.pdf"
            res = subprocess.run([PAPYROS, "build", str(proj), "-o", str(pdf)], capture_output=True, text=True)
            if res.returncode != 0:
                print(f"✗ {name}: build failed\n{res.stderr.strip()}")
                failed += 1
            elif build_only:
                print(f"• {name}.pdf")

    if build_only:
        return 1 if failed else 0

    en16931_xsl = ensure_schematron(EN16931_ZIP)
    xrechnung_xsl = ensure_schematron(XRECHNUNG_ZIP)

    with SchematronRunner() as runner:
        for proj in projects:
            name = proj.stem
            pdf = OUT_DIR / f"{name}.pdf"
            if not pdf.exists():
                continue
            errs = validate_pdf(pdf, runner, en16931_xsl, xrechnung_xsl)
            if not errs:
                print(f"✓ {name}")
            else:
                print(f"✗ {name}")
                for e in errs[:8]:
                    print(f"    {e}")
                failed += 1

    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
