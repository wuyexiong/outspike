fn main() {
    if let Ok(diag_json) = outscout::headless_diagnostics_json() {
        tracing::debug!(diagnostics = %diag_json, "Outscout Milestone 1 headless core initialized");
    }
}
