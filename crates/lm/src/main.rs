use std::process::ExitCode;

use styx_lm::{run, LmError, UreqTransport};

fn main() -> ExitCode {
    match real_main() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("lm: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Build the real Anthropic transport from the environment and pump stdin to
/// stdout. Kept tiny: the testable pipeline is [`styx_lm::run`]; this glue is
/// covered end-to-end by `tests/cli.rs`.
fn real_main() -> Result<(), LmError> {
    let transport = UreqTransport::from_env()?;
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    run(stdin.lock(), stdout.lock(), &transport)
}
