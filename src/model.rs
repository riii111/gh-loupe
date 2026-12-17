pub struct Target {
    pub repository: String,
    pub number: String,
}

pub struct CheckWaitOptions {
    pub head: String,
    pub timeout_seconds: u64,
}

#[derive(Clone, Copy)]
pub struct CheckDiagnosticsOptions {
    pub selection: CheckSelection,
    pub failed_diagnostics: bool,
    pub include_failed_logs: bool,
    pub timeout_seconds: u64,
    pub quiet: bool,
}

#[derive(Clone, Copy)]
pub enum CheckSelection {
    All,
    FailedOnly,
}
