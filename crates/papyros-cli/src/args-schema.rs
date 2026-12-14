//! `papyros schema`: die deklarierten Props eines Projekts als JSON Schema ausgeben.

use akku::cli::{Arg, Command, Matches};
use papyros::Diagnostic;

use crate::input::open;

pub fn command() -> Command {
    Command::new("schema").about("Export declared props as JSON Schema").arg(Arg::positional("project").required(true))
}

pub fn run(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    let (_, project) = open(m)?;
    let json = project.props_json_schema()?;
    println!("{}", akku::json::to_string_pretty(&json));
    Ok(())
}
