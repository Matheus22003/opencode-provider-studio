use std::fmt;

/// Códigos de erro estáveis, usados pela interface para decidir como reagir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    ParseError,
    ReadError,
    WriteError,
    Validation,
    Conflict,
    ProviderNotFound,
    ModelNotFound,
    ProviderExists,
    ModelExists,
    ValidationError,
    NoChange,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::ParseError => "PARSE_ERROR",
            ErrorCode::ReadError => "READ_ERROR",
            ErrorCode::WriteError => "WRITE_ERROR",
            ErrorCode::Validation => "VALIDATION",
            ErrorCode::Conflict => "CONFLICT",
            ErrorCode::ProviderNotFound => "PROVIDER_NOT_FOUND",
            ErrorCode::ModelNotFound => "MODEL_NOT_FOUND",
            ErrorCode::ProviderExists => "PROVIDER_EXISTS",
            ErrorCode::ModelExists => "MODEL_EXISTS",
            ErrorCode::ValidationError => "VALIDATION",
            ErrorCode::NoChange => "NO_CHANGE",
        }
    }
}

/// Erro de domínio ou de arquivo, com mensagem pronta para exibir em português.
#[derive(Debug, Clone)]
pub struct StudioError {
    pub code: ErrorCode,
    pub message: String,
    /// Lista de problemas de validação (quando houver).
    pub errors: Vec<String>,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

impl StudioError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            errors: Vec::new(),
            line: None,
            column: None,
        }
    }

    pub fn validation(errors: Vec<String>) -> Self {
        Self {
            code: ErrorCode::Validation,
            message: errors.join(" "),
            errors,
            line: None,
            column: None,
        }
    }

    pub fn with_errors(mut self, errors: Vec<String>) -> Self {
        if !errors.is_empty() {
            self.errors = errors;
        }
        self
    }
}

impl fmt::Display for StudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for StudioError {}

impl From<std::io::Error> for StudioError {
    fn from(error: std::io::Error) -> Self {
        StudioError::new(ErrorCode::ReadError, error.to_string())
    }
}
