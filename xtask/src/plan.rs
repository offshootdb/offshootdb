//! `cargo xtask plan`: check the development plan, then rebuild its page.

use crate::{Outcome, Stop, require, run_status};
use std::path::Path;
use std::process::{Command, ExitCode};

pub fn run(root: &Path) -> Outcome {
    require(
        "python3",
        &["--version"],
        "brew install python3 (on Linux: sudo apt-get install python3)",
    )?;
    for script in ["check_plan.py", "build_page.py"] {
        let path = root.join("docs/development-plan/tools").join(script);
        if !path.is_file() {
            return Err(Stop(format!("{} is missing", path.display())));
        }
        let mut python = Command::new("python3");
        python.arg(&path).current_dir(root);
        let status = run_status(&mut python)?;
        if !status.success() {
            // The script's own exit code is passed on.
            let code = status.code().and_then(|c| u8::try_from(c).ok());
            return Ok(ExitCode::from(code.unwrap_or(1)));
        }
    }
    Ok(ExitCode::SUCCESS)
}
