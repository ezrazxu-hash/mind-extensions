use serde_json::{json, Value};
use shinian::{agent, library::Settings, Result, INVALID};
fn run() -> Result<Value> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 2 {
        return Err(INVALID);
    }
    let input = serde_json::from_reader(std::io::stdin()).map_err(|_| INVALID)?;
    agent(&Settings::load()?, args[1].to_str().ok_or(INVALID)?, input)
}
fn main() {
    match run() {
        Ok(v) => println!("{v}"),
        Err(code) => {
            println!(
                "{}",
                json!({"ok":false,"code":code,"retryable":code=="BUSY"})
            );
            std::process::exit(1)
        }
    }
}
