//! `cargo run --bin plan` prints what the seller would do right now, as JSON.
//! Read-only: no login and no listing.

fn main() {
    match frameforge_trader_lib::plan_once() {
        Ok(plan) => println!("{}", serde_json::to_string_pretty(&plan).expect("a plan is plain data")),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
