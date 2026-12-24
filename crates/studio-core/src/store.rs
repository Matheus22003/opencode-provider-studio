//! Operações de alto nível: criar/editar/excluir provedor e modelo, ativar/desativar,
//! modelo padrão, backups, restauração, detecção de conflito por hash e recarga do OpenCode.

use crate::config_file::{
    self, LoadedConfig, PROVIDER_BACKUP_MARKER, add_model_text, add_provider_text, read_config,
    remove_model_text, remove_provider_text, set_default_model_text, set_model_disabled_text,
    set_provider_enabled_text, update_model_text, update_provider_text, write_config_file,
};
use crate::domain::{
    ConfigSummary, ModelContext, ModelInput, ProviderContext, ProviderInput, ValidModel,
    ValidProvider, build_model_entry, build_provider_entry, parse_selector, summarize_config,
    validate_model, validate_provider,
};
use crate::error::{ErrorCode, StudioError};
use crate::text::sha256_hex;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

/// Uma conta/conexão salva no `/connect` do OpenCode, só para exibição.
#[derive(Debug, Clone, Default)]
pub struct AccountInfo {
    pub label: String,
    pub method: String,
    /// `true` quando é uma credencial salva (`type: "credential"`); `false` para `env`.
    pub is_credential: bool,
    pub variable: String,
}

#[derive(Debug, Clone, Default)]
pub struct ProviderAccounts {
    pub provider_id: String,
    pub accounts: Vec<AccountInfo>,
}

#[derive(Debug, Clone)]
pub struct ReloadResult {
    pub ok: bool,
    pub skipped: bool,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct WriteReport {
    pub written: bool,
    pub backup_path: Option<PathBuf>,
    pub reload: ReloadResult,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub path: PathBuf,
    pub exists: bool,
    pub hash: String,
    pub text: String,
    pub summary: ConfigSummary,
    pub accounts: Vec<ProviderAccounts>,
    pub policy_count: usize,
}

#[derive(Debug, Clone)]
pub struct MutationResult {
    pub snapshot: Snapshot,
    pub report: WriteReport,
    pub removed: Option<RemovedInfo>,
}

#[derive(Debug, Clone, Default)]
pub struct RemovedInfo {
    pub id: String,
    pub models: usize,
}

#[derive(Debug, Clone)]
pub struct BackupEntry {
    pub name: String,
    pub size: u64,
    pub modified_unix: i64,
}

/// O que pode ser recarregado: o app nativo usa `opencode reload`; os testes usam um fake.
pub type ReloadFn = Arc<dyn Fn() -> ReloadResult + Send + Sync>;
/// Fonte do indicador de contas do `/connect` (normalmente `opencode auth list --format json`).
pub type AccountsFn = Arc<dyn Fn() -> Option<Vec<ProviderAccounts>> + Send + Sync>;

/// `Store` é barato de clonar (`Arc` por dentro): a interface nativa usa clones em
/// threads de fundo para não travar a janela enquanto o OpenCode recarrega.
#[derive(Clone)]
pub struct Store {
    pub config_path: PathBuf,
    pub backup: bool,
    pub dry_run: bool,
    pub no_reload: bool,
    reloader: ReloadFn,
    accounts_source: AccountsFn,
}

pub fn run_opencode(args: &[&str], timeout_capable: bool) -> (bool, String, String) {
    let _ = timeout_capable;
    let mut cmd = Command::new("opencode");
    cmd.args(args);
    cmd.stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match cmd.output() {
        Ok(output) => {
            let ok = output.status.success();
            (
                ok,
                String::from_utf8_lossy(&output.stdout).to_string(),
                String::from_utf8_lossy(&output.stderr).to_string(),
            )
        }
        Err(error) => (false, String::new(), error.to_string()),
    }
}

pub fn default_reloader() -> ReloadResult {
    let (ok, stdout, stderr) = run_opencode(&["reload"], true);
    let message = if ok { stdout } else { stderr };
    ReloadResult {
        ok,
        skipped: false,
        message: message.trim().to_string(),
    }
}

/// Lê as contas do `/connect` chamando `opencode auth list --format json`.
pub fn probe_accounts() -> Option<Vec<ProviderAccounts>> {
    let (ok, stdout, _) = run_opencode(&["auth", "list", "--format", "json"], false);
    if !ok {
        return None;
    }
    let start = stdout.find(['{', '['])?;
    let end = stdout.rfind([']', '}'])?;
    if end <= start {
        return None;
    }
    let parsed: serde_json::Value = serde_json::from_str(&stdout[start..=end]).ok()?;
    let items = parsed.as_array()?;
    let mut out = Vec::new();
    for item in items {
        let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let mut accounts = Vec::new();
        if let Some(list) = item.get("connections").and_then(|v| v.as_array()) {
            for connection in list {
                if !connection.is_object() {
                    continue;
                }
                let is_credential =
                    connection.get("type").and_then(|v| v.as_str()) == Some("credential");
                let label = connection
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let method = connection
                    .get("method")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let variable = if is_credential {
                    String::new()
                } else {
                    connection
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string()
                };
                accounts.push(AccountInfo {
                    label,
                    method,
                    is_credential,
                    variable,
                });
            }
        }
        out.push(ProviderAccounts {
            provider_id: id.to_string(),
            accounts,
        });
    }
    Some(out)
}

impl Store {
    pub fn new(config_path: PathBuf) -> Self {
        Self {
            config_path,
            backup: true,
            dry_run: false,
            no_reload: false,
            reloader: Arc::new(default_reloader),
            accounts_source: Arc::new(probe_accounts),
        }
    }

    pub fn with_reloader(
        mut self,
        reloader: impl Fn() -> ReloadResult + Send + Sync + 'static,
    ) -> Self {
        self.reloader = Arc::new(reloader);
        self
    }

    pub fn with_accounts(
        mut self,
        source: impl Fn() -> Option<Vec<ProviderAccounts>> + Send + Sync + 'static,
    ) -> Self {
        self.accounts_source = Arc::new(source);
        self
    }

    pub fn with_dry_run(mut self, dry_run: bool) -> Self {
        self.dry_run = dry_run;
        self
    }

    pub fn with_backup(mut self, backup: bool) -> Self {
        self.backup = backup;
        self
    }

    pub fn with_no_reload(mut self, no_reload: bool) -> Self {
        self.no_reload = no_reload;
        self
    }

    fn load(&self) -> Result<LoadedConfig, StudioError> {
        read_config(&self.config_path)
    }

    fn snapshot_from(&self, loaded: &LoadedConfig) -> Snapshot {
        let summary = summarize_config(&loaded.doc);
        let accounts = (self.accounts_source)().unwrap_or_default();
        Snapshot {
            path: loaded.path.clone(),
            exists: loaded.exists,
            hash: sha256_hex(&loaded.text),
            text: loaded.text.clone(),
            summary,
            accounts,
            policy_count: crate::domain::summarize_config(&loaded.doc).policy_count,
        }
    }

    pub fn snapshot(&self) -> Result<Snapshot, StudioError> {
        let loaded = self.load()?;
        Ok(self.snapshot_from(&loaded))
    }

    /// Lê e resume o arquivo sem consultar o OpenCode (contas do `/connect` ficam vazias).
    /// É rápido e não depende de processo externo; a interface preenche as contas à parte.
    pub fn snapshot_local(&self) -> Result<Snapshot, StudioError> {
        let loaded = self.load()?;
        let summary = summarize_config(&loaded.doc);
        let policy_count = summary.policy_count;
        Ok(Snapshot {
            path: loaded.path.clone(),
            exists: loaded.exists,
            hash: sha256_hex(&loaded.text),
            text: loaded.text,
            summary,
            accounts: Vec::new(),
            policy_count,
        })
    }

    fn check_hash(&self, loaded: &LoadedConfig, base_hash: &str) -> Result<(), StudioError> {
        if base_hash.is_empty() {
            return Ok(());
        }
        if sha256_hex(&loaded.text) != base_hash {
            return Err(StudioError::new(
                ErrorCode::Conflict,
                "O arquivo de configuração mudou depois que a página foi carregada. Recarreguei a lista atualizada; revise antes de tentar de novo.",
            ));
        }
        Ok(())
    }

    fn commit(
        &self,
        new_text: &str,
        notes: Vec<String>,
        removed: Option<RemovedInfo>,
    ) -> Result<MutationResult, StudioError> {
        let doc = config_file::parse_config(new_text, &self.config_path)?;
        let summary = summarize_config(&doc);
        let write = write_config_file(&self.config_path, new_text, self.backup, self.dry_run)?;

        let reload = if self.dry_run {
            ReloadResult {
                ok: false,
                skipped: true,
                message: "Dry-run: nada foi gravado nem recarregado.".into(),
            }
        } else if self.no_reload {
            ReloadResult {
                ok: true,
                skipped: true,
                message: "Recarga automática desligada; use /reload no OpenCode.".into(),
            }
        } else {
            (self.reloader)()
        };

        // A consulta de contas (`opencode auth list`) é um processo externo e fica fora
        // da gravação: quem chama mantém as contas já conhecidas ou consulta em segundo plano.
        let policy_count = summary.policy_count;
        let snapshot = Snapshot {
            path: self.config_path.clone(),
            exists: true,
            hash: sha256_hex(new_text),
            text: new_text.to_string(),
            summary,
            accounts: Vec::new(),
            policy_count,
        };
        Ok(MutationResult {
            snapshot,
            report: WriteReport {
                written: write.written,
                backup_path: write.backup_path,
                reload,
                notes,
            },
            removed,
        })
    }

    fn mutate<T>(
        &self,
        base_hash: &str,
        transform: impl FnOnce(
            &LoadedConfig,
        )
            -> Result<(String, Vec<String>, Option<RemovedInfo>, T), StudioError>,
    ) -> Result<(MutationResult, T), StudioError> {
        let loaded = self.load()?;
        self.check_hash(&loaded, base_hash)?;
        let (text, notes, removed, extra) = transform(&loaded)?;
        let result = self.commit(&text, notes, removed)?;
        Ok((result, extra))
    }

    // ---------------- Provedores ----------------

    pub fn create_provider(
        &self,
        input: &ProviderInput,
        base_hash: &str,
    ) -> Result<MutationResult, StudioError> {
        let (result, _) = self.mutate(base_hash, |loaded| {
            let existing_ids: Vec<String> = loaded
                .doc
                .get("providers")
                .and_then(|p| p.as_object())
                .map(|p| p.keys().cloned().collect())
                .unwrap_or_default();
            let ctx = ProviderContext {
                editing: false,
                current_id: "",
                existing_ids: &existing_ids,
                existing_catalog: false,
            };
            let valid: ValidProvider = validate_provider(input, &ctx)?;
            let entry = build_provider_entry(&serde_json::Value::Null, &valid);
            let text = add_provider_text(&loaded.text, &valid.id, &entry, &self.config_path)?;
            Ok((text, Vec::new(), None, ()))
        })?;
        Ok(result)
    }

    pub fn update_provider(
        &self,
        id: &str,
        input: &ProviderInput,
        base_hash: &str,
    ) -> Result<MutationResult, StudioError> {
        let (result, _) = self.mutate(base_hash, |loaded| {
            let provider = loaded
                .doc
                .get("providers")
                .and_then(|p| p.get(id))
                .filter(|p| p.is_object())
                .ok_or_else(|| {
                    StudioError::new(
                        ErrorCode::ProviderNotFound,
                        format!("Provedor \"{id}\" não encontrado em providers."),
                    )
                })?;
            let ctx = ProviderContext {
                editing: true,
                current_id: id,
                existing_ids: &[],
                existing_catalog: crate::domain::summarize_config(&loaded.doc)
                    .providers
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| p.catalog)
                    .unwrap_or(false),
            };
            let valid = validate_provider(input, &ctx)?;
            let entry = build_provider_entry(provider, &valid);
            let text = update_provider_text(&loaded.text, id, &entry, &self.config_path)?;
            Ok((text, Vec::new(), None, ()))
        })?;
        Ok(result)
    }

    pub fn delete_provider(
        &self,
        id: &str,
        base_hash: &str,
    ) -> Result<MutationResult, StudioError> {
        let (result, _) = self.mutate(base_hash, |loaded| {
            let models = loaded
                .doc
                .get("providers")
                .and_then(|p| p.get(id))
                .and_then(|p| p.get("models"))
                .and_then(|m| m.as_object())
                .map(|m| m.len())
                .unwrap_or(0);
            if loaded
                .doc
                .get("providers")
                .and_then(|p| p.get(id))
                .is_none()
            {
                return Err(StudioError::new(
                    ErrorCode::ProviderNotFound,
                    format!("Provedor \"{id}\" não encontrado em providers."),
                ));
            }
            let text = remove_provider_text(&loaded.text, id, &self.config_path)?;
            Ok((
                text,
                Vec::new(),
                Some(RemovedInfo {
                    id: id.to_string(),
                    models,
                }),
                (),
            ))
        })?;
        Ok(result)
    }

    pub fn set_provider_enabled(
        &self,
        id: &str,
        enabled: bool,
        base_hash: &str,
    ) -> Result<MutationResult, StudioError> {
        let (result, _) = self.mutate(base_hash, |loaded| {
            let outcome = set_provider_enabled_text(&loaded.text, id, enabled, &self.config_path)?;
            let mut notes = Vec::new();
            if enabled && outcome.allow_exception {
                notes.push("O provedor era bloqueado por uma política ampla. Uma exceção explícita foi adicionada ao final da lista de políticas.".to_string());
            }
            Ok((outcome.text, notes, None, ()))
        })?;
        Ok(result)
    }

    // ---------------- Modelos ----------------

    pub fn add_model(
        &self,
        provider_id: &str,
        input: &ModelInput,
        base_hash: &str,
    ) -> Result<MutationResult, StudioError> {
        let (result, _) = self.mutate(base_hash, |loaded| {
            let provider = loaded
                .doc
                .get("providers")
                .and_then(|p| p.get(provider_id))
                .filter(|p| p.is_object())
                .ok_or_else(|| {
                    StudioError::new(
                        ErrorCode::ProviderNotFound,
                        format!("Provedor \"{provider_id}\" não encontrado em providers."),
                    )
                })?;
            let existing_ids: Vec<String> = provider
                .get("models")
                .and_then(|m| m.as_object())
                .map(|m| m.keys().cloned().collect())
                .unwrap_or_default();
            let ctx = ModelContext {
                editing: false,
                current_id: "",
                existing_ids: &existing_ids,
            };
            let valid: ValidModel = validate_model(input, &ctx)?;
            let entry = build_model_entry(&serde_json::Value::Null, &valid);
            let text = add_model_text(
                &loaded.text,
                provider_id,
                &valid.id,
                &entry,
                &self.config_path,
            )?;
            Ok((text, Vec::new(), None, ()))
        })?;
        Ok(result)
    }

    pub fn update_model(
        &self,
        provider_id: &str,
        model_id: &str,
        input: &ModelInput,
        base_hash: &str,
    ) -> Result<MutationResult, StudioError> {
        let (result, _) = self.mutate(base_hash, |loaded| {
            config_file::require_model(&loaded.doc, provider_id, model_id)?;
            let existing = &loaded.doc["providers"][provider_id]["models"][model_id];
            let ctx = ModelContext {
                editing: true,
                current_id: model_id,
                existing_ids: &[],
            };
            let valid = validate_model(input, &ctx)?;
            let entry = build_model_entry(existing, &valid);
            let text = update_model_text(
                &loaded.text,
                provider_id,
                model_id,
                &entry,
                &self.config_path,
            )?;
            Ok((text, Vec::new(), None, ()))
        })?;
        Ok(result)
    }

    pub fn delete_model(
        &self,
        provider_id: &str,
        model_id: &str,
        base_hash: &str,
    ) -> Result<MutationResult, StudioError> {
        let (result, _) = self.mutate(base_hash, |loaded| {
            config_file::require_model(&loaded.doc, provider_id, model_id)?;
            let text = remove_model_text(&loaded.text, provider_id, model_id, &self.config_path)?;
            Ok((text, Vec::new(), None, ()))
        })?;
        Ok(result)
    }

    pub fn set_model_disabled(
        &self,
        provider_id: &str,
        model_id: &str,
        disabled: bool,
        base_hash: &str,
    ) -> Result<MutationResult, StudioError> {
        let (result, _) = self.mutate(base_hash, |loaded| {
            config_file::require_model(&loaded.doc, provider_id, model_id)?;
            let text = set_model_disabled_text(
                &loaded.text,
                provider_id,
                model_id,
                disabled,
                &self.config_path,
            )?;
            Ok((text, Vec::new(), None, ()))
        })?;
        Ok(result)
    }

    /// Oculta ou mostra vários modelos de um provedor numa única gravação (um backup, uma recarga).
    /// IDs que não existem mais são ignorados.
    pub fn set_models_disabled(
        &self,
        provider_id: &str,
        model_ids: &[String],
        disabled: bool,
        base_hash: &str,
    ) -> Result<MutationResult, StudioError> {
        let (result, _) = self.mutate(base_hash, |loaded| {
            config_file::require_provider(&loaded.doc, provider_id)?;
            let text = config_file::set_models_disabled_text(
                &loaded.text,
                provider_id,
                model_ids,
                disabled,
                &self.config_path,
            )?;
            Ok((text, Vec::new(), None, ()))
        })?;
        Ok(result)
    }

    /// Exclui vários modelos de um provedor numa única gravação (um backup, uma recarga).
    /// IDs que não existem mais são ignorados.
    pub fn delete_models(
        &self,
        provider_id: &str,
        model_ids: &[String],
        base_hash: &str,
    ) -> Result<MutationResult, StudioError> {
        let (result, removed_count) = self.mutate(base_hash, |loaded| {
            let provider = config_file::require_provider(&loaded.doc, provider_id)?;
            let models = provider.get("models").and_then(|m| m.as_object());
            let removed = model_ids
                .iter()
                .filter(|id| models.map(|m| m.contains_key(id.as_str())).unwrap_or(false))
                .count();
            let text = config_file::remove_models_text(
                &loaded.text,
                provider_id,
                model_ids,
                &self.config_path,
            )?;
            Ok((text, Vec::new(), None, removed))
        })?;
        Ok(MutationResult {
            removed: Some(RemovedInfo {
                id: provider_id.to_string(),
                models: removed_count,
            }),
            ..result
        })
    }

    // ---------------- Modelo padrão ----------------

    pub fn set_default_model(
        &self,
        selector: &str,
        base_hash: &str,
    ) -> Result<MutationResult, StudioError> {
        let (result, _) = self.mutate(base_hash, |loaded| {
            let value = selector.trim();
            if value.is_empty() {
                let text = set_default_model_text(&loaded.text, None, &self.config_path)?;
                return Ok((text, Vec::new(), None, ()));
            }
            let (provider_id, model_id) = parse_selector(value)?;
            let provider = loaded
                .doc
                .get("providers")
                .and_then(|p| p.get(&provider_id))
                .filter(|p| p.is_object())
                .ok_or_else(|| {
                    StudioError::new(
                        ErrorCode::ModelNotFound,
                        format!("O modelo \"{value}\" não existe nesta configuração."),
                    )
                })?;
            let entry = provider
                .get("models")
                .and_then(|m| m.get(&model_id))
                .ok_or_else(|| {
                    StudioError::new(
                        ErrorCode::ModelNotFound,
                        format!("O modelo \"{value}\" não existe nesta configuração."),
                    )
                })?;
            if entry.get("disabled").and_then(|v| v.as_bool()) == Some(true) {
                return Err(StudioError::new(
                    ErrorCode::Validation,
                    format!("O modelo \"{value}\" está oculto. Ative-o antes de torná-lo padrão."),
                ));
            }
            let text = set_default_model_text(&loaded.text, Some(value), &self.config_path)?;
            Ok((text, Vec::new(), None, ()))
        })?;
        Ok(result)
    }

    // ---------------- Backups ----------------

    pub fn list_backups(&self) -> Vec<BackupEntry> {
        let dir = self
            .config_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let base = self
            .config_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut entries: Vec<BackupEntry> = match fs::read_dir(&dir) {
            Ok(read) => read
                .filter_map(|item| item.ok())
                .filter_map(|item| {
                    let name = item.file_name().to_string_lossy().to_string();
                    if !config_file::is_provider_backup_name(&base, &name) {
                        return None;
                    }
                    let meta = item.metadata().ok()?;
                    let modified = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                    Some(BackupEntry {
                        name,
                        size: meta.len(),
                        modified_unix: modified,
                    })
                })
                .collect(),
            Err(_) => Vec::new(),
        };
        entries.sort_by(|a, b| {
            b.modified_unix
                .cmp(&a.modified_unix)
                .then(b.name.cmp(&a.name))
        });
        entries
    }

    pub fn backup_text(&self, name: &str) -> Result<(String, PathBuf), StudioError> {
        let invalid = || StudioError::new(ErrorCode::Validation, "Nome de backup inválido.");
        if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
            return Err(invalid());
        }
        let base = self
            .config_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if !config_file::is_provider_backup_name(&base, name) {
            return Err(invalid());
        }
        let dir = self
            .config_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let full = dir.join(name);
        let text = fs::read_to_string(&full).map_err(|error| {
            StudioError::new(
                ErrorCode::ReadError,
                format!("Não foi possível ler o backup {}: {error}", full.display()),
            )
        })?;
        config_file::parse_config(&text, &full)?;
        Ok((text, full))
    }

    pub fn restore_backup(
        &self,
        name: &str,
        base_hash: &str,
    ) -> Result<MutationResult, StudioError> {
        let (result, _) = self.mutate(base_hash, |loaded| {
            let (text, full) = self.backup_text(name)?;
            let _ = loaded;
            let _ = full;
            Ok((text, vec![format!("Backup restaurado: {name}")], None, ()))
        })?;
        Ok(result)
    }

    pub fn reload_opencode(&self) -> ReloadResult {
        (self.reloader)()
    }

    /// Consulta as contas do `/connect` agora (normalmente `opencode auth list`).
    /// É uma chamada bloqueante: a interface nativa roda isto numa thread de fundo.
    pub fn refresh_accounts(&self) -> Option<Vec<ProviderAccounts>> {
        (self.accounts_source)()
    }

    pub fn config_dir(&self) -> &Path {
        self.config_path.parent().unwrap_or_else(|| Path::new("."))
    }
}

/// Sufixo dos backups gerados pelo Provider Studio (reexportado para a UI).
pub const BACKUP_MARKER: &str = PROVIDER_BACKUP_MARKER;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn temp_dir(tag: &str) -> PathBuf {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("studio-store-{tag}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    const FIXTURE: &str = include_str!("../../../test/fixtures/opencode.jsonc");

    fn store_with_fixture(tag: &str) -> (Store, PathBuf) {
        let dir = temp_dir(tag);
        let path = dir.join("opencode.jsonc");
        fs::write(&path, FIXTURE).unwrap();
        let store = Store::new(path.clone())
            .with_no_reload(true)
            .with_accounts(|| None);
        (store, dir)
    }

    fn provider_input(id: &str) -> ProviderInput {
        ProviderInput {
            id: id.into(),
            name: "Novo Gateway".into(),
            catalog: false,
            package: "@opencode/ai/providers/openai-compatible".into(),
            base_url: "https://novo.example/v1".into(),
            env: vec!["NOVO_API_KEY".into()],
            headers: vec![("X-Tenant".into(), "abc".into())],
            body: [("store".to_string(), serde_json::json!(false))]
                .into_iter()
                .collect(),
        }
    }

    #[test]
    fn snapshot_do_fixture() {
        let (store, dir) = store_with_fixture("snap");
        let snap = store.snapshot().unwrap();
        assert!(snap.exists);
        assert_eq!(snap.summary.default_model, "demo/demo-model");
        assert_eq!(snap.summary.providers.len(), 2);
        assert_eq!(snap.summary.providers[0].id, "demo");
        assert_eq!(
            snap.summary.providers[1]
                .models
                .iter()
                .filter(|m| m.disabled)
                .count(),
            1
        );
        assert!(snap.text.contains("// Exemplo de gateway"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn cria_provedor_preservando_comentarios_crlf_e_backup() {
        let (store, dir) = store_with_fixture("create");
        let before = fs::read(&store.config_path).unwrap();
        let snap = store.snapshot().unwrap();
        let result = store
            .create_provider(&provider_input("novo"), &snap.hash)
            .unwrap();
        let saved = fs::read_to_string(&store.config_path).unwrap();
        let doc = config_file::parse_config(&saved, &store.config_path).unwrap();
        assert_eq!(
            doc["providers"]["novo"]["name"],
            serde_json::json!("Novo Gateway")
        );
        assert_eq!(
            doc["providers"]["novo"]["settings"]["baseURL"],
            serde_json::json!("https://novo.example/v1")
        );
        assert_eq!(
            doc["providers"]["novo"]["env"],
            serde_json::json!(["NOVO_API_KEY"])
        );
        assert_eq!(
            doc["providers"]["novo"]["headers"],
            serde_json::json!({"X-Tenant": "abc"})
        );
        assert_eq!(
            doc["providers"]["novo"]["body"],
            serde_json::json!({"store": false})
        );
        assert!(saved.contains("// Exemplo de gateway"));
        assert_eq!(
            saved.matches("\r\n").count(),
            String::from_utf8_lossy(&before).matches("\r\n").count()
        );
        let backup = result.report.backup_path.expect("backup criado");
        assert_eq!(fs::read(&backup).unwrap(), before);
        assert!(result.report.written);
        assert!(result.report.reload.skipped);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn recusa_provedor_duplicado_e_invalido_sem_gravar() {
        let (store, dir) = store_with_fixture("dup");
        let before = fs::read(&store.config_path).unwrap();
        let snap = store.snapshot().unwrap();
        let mut dup = provider_input("demo");
        dup.name = "X".into();
        let err = store.create_provider(&dup, &snap.hash).unwrap_err();
        assert_eq!(err.code, ErrorCode::Validation);
        assert!(
            err.errors
                .iter()
                .any(|e| e.contains("Já existe um provedor"))
        );

        let mut bad = provider_input("x");
        bad.name = "".into();
        bad.package = "".into();
        bad.base_url = "nota-url".into();
        let err = store.create_provider(&bad, &snap.hash).unwrap_err();
        assert!(err.errors.len() >= 3);
        assert_eq!(fs::read(&store.config_path).unwrap(), before);
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            1,
            "nenhum arquivo novo no diretório"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn edita_provedor_mantendo_modelos() {
        let (store, dir) = store_with_fixture("update");
        let snap = store.snapshot().unwrap();
        let mut input = provider_input("demo");
        input.name = "Demo Renomeado".into();
        input.base_url = "https://novo.demo.example/v1".into();
        input.env = vec!["DEMO_API_KEY".into(), "DEMO_EXTRA".into()];
        input.headers = vec![];
        input.body.clear();
        store.update_provider("demo", &input, &snap.hash).unwrap();
        let doc = config_file::parse_config(
            &fs::read_to_string(&store.config_path).unwrap(),
            &store.config_path,
        )
        .unwrap();
        assert_eq!(
            doc["providers"]["demo"]["name"],
            serde_json::json!("Demo Renomeado")
        );
        assert_eq!(
            doc["providers"]["demo"]["env"],
            serde_json::json!(["DEMO_API_KEY", "DEMO_EXTRA"])
        );
        assert_eq!(
            doc["providers"]["demo"]["settings"]["baseURL"],
            serde_json::json!("https://novo.demo.example/v1")
        );
        let models = doc["providers"]["demo"]["models"].as_object().unwrap();
        assert!(models.contains_key("demo-model"));
        assert!(models.contains_key("demo-hidden"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn desativa_e_ativa_provedor_com_politica_ampla() {
        let dir = temp_dir("toggle");
        let path = dir.join("opencode.jsonc");
        fs::write(
            &path,
            r##"{
  "model": "demo/x",
  "providers": {
    "demo": { "name": "Demo", "package": "p", "settings": { "baseURL": "https://x/v1" }, "models": {} }
  },
  "policies": [
    { "action": "provider.use", "resource": "*", "effect": "deny" }
  ]
}
"##,
        )
        .unwrap();
        let store = Store::new(path.clone())
            .with_no_reload(true)
            .with_accounts(|| None);
        let snap = store.snapshot().unwrap();
        assert!(!snap.summary.providers[0].enabled);
        assert_eq!(snap.summary.providers[0].denied_by, Some("policy"));

        let result = store
            .set_provider_enabled("demo", true, &snap.hash)
            .unwrap();
        assert!(result.snapshot.summary.providers[0].enabled);
        assert_eq!(result.report.notes.len(), 1);
        let doc = config_file::parse_config(&fs::read_to_string(&path).unwrap(), &path).unwrap();
        assert_eq!(
            doc["policies"],
            serde_json::json!([
                {"action": "provider.use", "resource": "*", "effect": "deny"},
                {"action": "provider.use", "resource": "demo", "effect": "allow"}
            ])
        );

        let result = store
            .set_provider_enabled("demo", false, &result.snapshot.hash)
            .unwrap();
        assert!(!result.snapshot.summary.providers[0].enabled);
        assert_eq!(
            result.snapshot.summary.providers[0].denied_by,
            Some("provider")
        );
        let doc = config_file::parse_config(&fs::read_to_string(&path).unwrap(), &path).unwrap();
        assert_eq!(
            doc["policies"],
            serde_json::json!([
                {"action": "provider.use", "resource": "*", "effect": "deny"},
                {"action": "provider.use", "resource": "demo", "effect": "deny"}
            ])
        );

        let result = store
            .delete_provider("demo", &result.snapshot.hash)
            .unwrap();
        let doc = config_file::parse_config(&fs::read_to_string(&path).unwrap(), &path).unwrap();
        assert_eq!(
            doc["policies"],
            serde_json::json!([{"action": "provider.use", "resource": "*", "effect": "deny"}])
        );
        assert_eq!(result.snapshot.summary.providers.len(), 0);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn exclui_provedor_com_modelos_e_politicas_explicitas() {
        let (store, dir) = store_with_fixture("delete-provider");
        let snap = store.snapshot().unwrap();
        let result = store
            .set_provider_enabled("demo", false, &snap.hash)
            .unwrap();
        let doc0 = config_file::parse_config(
            &fs::read_to_string(&store.config_path).unwrap(),
            &store.config_path,
        )
        .unwrap();
        assert!(
            doc0["policies"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["resource"] == "demo" && r["effect"] == "deny")
        );
        let out = store
            .delete_provider("demo", &result.snapshot.hash)
            .unwrap();
        let doc = config_file::parse_config(
            &fs::read_to_string(&store.config_path).unwrap(),
            &store.config_path,
        )
        .unwrap();
        assert!(doc["providers"].get("demo").is_none());
        assert!(doc["providers"].get("claude-demo").is_some());
        assert!(
            !doc["policies"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["resource"] == "demo")
        );
        assert!(
            doc["policies"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["resource"] == "openai")
        );
        assert_eq!(out.removed.as_ref().unwrap().models, 2);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn conflito_quando_arquivo_muda_por_fora() {
        let (store, dir) = store_with_fixture("conflict");
        let snap = store.snapshot().unwrap();
        let text = fs::read_to_string(&store.config_path)
            .unwrap()
            .replace("Demo Gateway", "Mudou Por Fora");
        fs::write(&store.config_path, text).unwrap();
        let err = store
            .create_provider(&provider_input("outro"), &snap.hash)
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Conflict);
        assert!(
            fs::read_to_string(&store.config_path)
                .unwrap()
                .contains("Mudou Por Fora")
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn modelos_adicionar_editar_ocultar_excluir() {
        let (store, dir) = store_with_fixture("models");
        let snap = store.snapshot().unwrap();
        let input = ModelInput {
            id: "new-model".into(),
            name: "New Model".into(),
            kind: "chat".into(),
            model_id: "provider-new".into(),
            context: "200000".into(),
            output: "32000".into(),
            tools: Some(true),
            variants: vec![crate::domain::VariantInput {
                id: "high".into(),
                effort: "high".into(),
            }],
        };
        let r1 = store.add_model("demo", &input, &snap.hash).unwrap();
        let doc = config_file::parse_config(
            &fs::read_to_string(&store.config_path).unwrap(),
            &store.config_path,
        )
        .unwrap();
        assert_eq!(
            doc["providers"]["demo"]["models"]["new-model"],
            serde_json::json!({
                "name": "New Model",
                "modelID": "provider-new",
                "limit": {"context": 200000, "output": 32000},
                "capabilities": {"tools": true},
                "variants": [{"id": "high", "settings": {"reasoningEffort": "high"}}]
            })
        );
        assert!(
            fs::read_to_string(&store.config_path)
                .unwrap()
                .contains("// Exemplo de gateway")
        );

        let update = ModelInput {
            id: "ignorado".into(),
            name: "".into(),
            kind: "image".into(),
            model_id: "".into(),
            context: "".into(),
            output: "".into(),
            tools: None,
            variants: vec![],
        };
        let r2 = store
            .update_model("demo", "new-model", &update, &r1.snapshot.hash)
            .unwrap();
        let doc = config_file::parse_config(
            &fs::read_to_string(&store.config_path).unwrap(),
            &store.config_path,
        )
        .unwrap();
        assert_eq!(
            doc["providers"]["demo"]["models"]["new-model"],
            serde_json::json!({"type": "image"})
        );

        let r3 = store
            .set_model_disabled("demo", "new-model", true, &r2.snapshot.hash)
            .unwrap();
        let doc = config_file::parse_config(
            &fs::read_to_string(&store.config_path).unwrap(),
            &store.config_path,
        )
        .unwrap();
        assert_eq!(
            doc["providers"]["demo"]["models"]["new-model"]["disabled"],
            serde_json::json!(true)
        );
        assert_eq!(
            doc["providers"]["demo"]["models"]["new-model"]["type"],
            serde_json::json!("image")
        );

        let r4 = store
            .delete_model("demo", "new-model", &r3.snapshot.hash)
            .unwrap();
        let doc = config_file::parse_config(
            &fs::read_to_string(&store.config_path).unwrap(),
            &store.config_path,
        )
        .unwrap();
        assert!(
            doc["providers"]["demo"]["models"]
                .get("new-model")
                .is_none()
        );
        let err = store
            .set_model_disabled("demo", "new-model", true, &r4.snapshot.hash)
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::ModelNotFound);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn reativa_modelo_com_disabled() {
        let (store, dir) = store_with_fixture("show-model");
        let snap = store.snapshot().unwrap();
        let r = store
            .set_model_disabled("demo", "demo-hidden", false, &snap.hash)
            .unwrap();
        let _ = r;
        let doc = config_file::parse_config(
            &fs::read_to_string(&store.config_path).unwrap(),
            &store.config_path,
        )
        .unwrap();
        assert_eq!(
            doc["providers"]["demo"]["models"]["demo-hidden"],
            serde_json::json!({})
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn exclui_ultimo_modelo_e_limpa_models_vazio() {
        let dir = temp_dir("last-model");
        let path = dir.join("opencode.jsonc");
        fs::write(
            &path,
            r#"{ "providers": { "p": { "name": "P", "package": "pkg", "settings": { "baseURL": "https://p/v1" }, "models": { "only": {} } } } }"#,
        )
        .unwrap();
        let store = Store::new(path.clone())
            .with_no_reload(true)
            .with_accounts(|| None);
        let snap = store.snapshot().unwrap();
        let r = store.delete_model("p", "only", &snap.hash).unwrap();
        let doc = config_file::parse_config(&fs::read_to_string(&path).unwrap(), &path).unwrap();
        assert!(doc["providers"]["p"].get("models").is_none());
        assert!(r.snapshot.summary.providers[0].models.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn modelo_padrao() {
        let (store, dir) = store_with_fixture("default");
        let snap = store.snapshot().unwrap();
        let r1 = store
            .set_default_model("demo/demo-hidden", &snap.hash)
            .unwrap_err();
        assert_eq!(r1.code, ErrorCode::Validation);
        let r2 = store
            .set_default_model("demo/nao-existe", &snap.hash)
            .unwrap_err();
        assert_eq!(r2.code, ErrorCode::ModelNotFound);
        let r3 = store.set_default_model("sembarra", &snap.hash).unwrap_err();
        assert_eq!(r3.code, ErrorCode::Validation);

        let r4 = store
            .set_default_model("claude-demo/claude-a", &snap.hash)
            .unwrap();
        assert_eq!(r4.snapshot.summary.default_model, "claude-demo/claude-a");
        let saved = fs::read_to_string(&store.config_path).unwrap();
        assert!(saved.contains("\"model\": \"claude-demo/claude-a\""));

        let r5 = store.set_default_model("", &r4.snapshot.hash).unwrap();
        assert_eq!(r5.snapshot.summary.default_model, "");
        let saved = fs::read_to_string(&store.config_path).unwrap();
        assert!(!saved.contains("\"model\""));
        assert!(saved.contains("// Modelo padrão ao abrir o OpenCode."));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn backups_listagem_e_restauracao() {
        let (store, dir) = store_with_fixture("backups");
        let snap = store.snapshot().unwrap();
        let r1 = store
            .add_model(
                "demo",
                &ModelInput {
                    id: "z".into(),
                    ..Default::default()
                },
                &snap.hash,
            )
            .unwrap();
        let first = r1.report.backup_path.clone().unwrap();
        let input = ProviderInput {
            id: "ignorado".into(),
            name: "Novo Nome".into(),
            catalog: false,
            package: "@opencode/ai/providers/openai-compatible".into(),
            base_url: "https://api.demo.example/v1".into(),
            env: vec![],
            headers: vec![],
            body: Default::default(),
        };
        let r2 = store
            .update_provider("demo", &input, &r1.snapshot.hash)
            .unwrap();
        let backups = store.list_backups();
        assert!(backups.len() >= 2);
        assert!(
            backups
                .iter()
                .any(|b| b.name == first.file_name().unwrap().to_string_lossy())
        );
        let r3 = store
            .restore_backup(
                &first.file_name().unwrap().to_string_lossy(),
                &r2.snapshot.hash,
            )
            .unwrap();
        let _ = r3;
        let doc = config_file::parse_config(
            &fs::read_to_string(&store.config_path).unwrap(),
            &store.config_path,
        )
        .unwrap();
        assert_eq!(
            doc["providers"]["demo"]["name"],
            serde_json::json!("Demo Gateway")
        );
        assert!(store.list_backups().len() >= 3);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn rejeita_nome_de_backup_invalido() {
        let (store, dir) = store_with_fixture("bad-backup");
        let snap = store.snapshot().unwrap();
        assert_eq!(
            store
                .restore_backup("../opencode.jsonc", &snap.hash)
                .unwrap_err()
                .code,
            ErrorCode::Validation
        );
        assert_eq!(
            store
                .restore_backup("outro.bak", &snap.hash)
                .unwrap_err()
                .code,
            ErrorCode::Validation
        );
        assert!(
            store
                .restore_backup("opencode.jsonc.before-x.bak", &snap.hash)
                .is_err()
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn chama_recarregador_e_reporta() {
        let dir = temp_dir("reload");
        let path = dir.join("opencode.jsonc");
        fs::write(&path, FIXTURE).unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let store = Store::new(path.clone())
            .with_accounts(|| None)
            .with_reloader(move || {
                c.fetch_add(1, Ordering::SeqCst);
                ReloadResult {
                    ok: true,
                    skipped: false,
                    message: "Configuração recarregada".into(),
                }
            });
        let snap = store.snapshot().unwrap();
        let r = store
            .add_model(
                "demo",
                &ModelInput {
                    id: "novo".into(),
                    ..Default::default()
                },
                &snap.hash,
            )
            .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(r.report.reload.ok);
        assert!(r.report.reload.message.contains("recarregada"));
        let rr = store.reload_opencode();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(rr.ok);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn dry_run_nao_grava() {
        let (store, dir) = store_with_fixture("dry");
        let store = store.with_dry_run(true);
        let before = fs::read_to_string(&store.config_path).unwrap();
        let snap = store.snapshot().unwrap();
        let r = store
            .create_provider(&provider_input("dry"), &snap.hash)
            .unwrap();
        assert!(!r.report.written);
        assert!(r.report.reload.skipped);
        assert_eq!(fs::read_to_string(&store.config_path).unwrap(), before);
        assert_eq!(store.list_backups().len(), 0);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn cria_arquivo_quando_nao_existe() {
        let dir = temp_dir("new-file");
        let path = dir.join("opencode.jsonc");
        let store = Store::new(path.clone())
            .with_no_reload(true)
            .with_accounts(|| None);
        let snap = store.snapshot().unwrap();
        assert!(!snap.exists);
        let r = store
            .create_provider(&provider_input("a"), &snap.hash)
            .unwrap();
        assert!(r.report.backup_path.is_none());
        let saved = fs::read_to_string(&path).unwrap();
        assert!(path.exists());
        assert!(saved.trim_start().starts_with('{'));
        let doc = config_file::parse_config(&saved, &path).unwrap();
        assert_eq!(
            doc["providers"]["a"]["name"],
            serde_json::json!("Novo Gateway")
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn contas_do_connect_sao_atribuidas() {
        let (store, dir) = store_with_fixture("accounts");
        let store = store.with_accounts(|| {
            Some(vec![ProviderAccounts {
                provider_id: "demo".into(),
                accounts: vec![AccountInfo {
                    label: "principal".into(),
                    method: "key".into(),
                    is_credential: true,
                    variable: String::new(),
                }],
            }])
        });
        let snap = store.snapshot().unwrap();
        assert_eq!(snap.accounts.len(), 1);
        assert_eq!(snap.accounts[0].accounts[0].label, "principal");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn snapshot_local_nao_consulta_contas() {
        let (store, dir) = store_with_fixture("local");
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let store = store.with_accounts(move || {
            c.fetch_add(1, Ordering::SeqCst);
            Some(vec![ProviderAccounts {
                provider_id: "demo".into(),
                accounts: vec![AccountInfo {
                    label: "principal".into(),
                    method: "key".into(),
                    is_credential: true,
                    variable: String::new(),
                }],
            }])
        });
        let snap = store.snapshot_local().unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 0, "não deve chamar opencode");
        assert!(snap.accounts.is_empty());
        assert_eq!(snap.summary.providers.len(), 2);
        assert!(snap.exists);
        let refreshed = store.refresh_accounts().unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(refreshed[0].accounts[0].label, "principal");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn mutacao_nao_consulta_contas() {
        let (store, dir) = store_with_fixture("mut-no-accounts");
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let store = store.with_accounts(move || {
            c.fetch_add(1, Ordering::SeqCst);
            None
        });
        let snap = store.snapshot_local().unwrap();
        let r = store
            .set_model_disabled("demo", "demo-model", true, &snap.hash)
            .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(r.snapshot.accounts.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn oculta_varios_modelos_numa_unica_gravacao() {
        let (store, dir) = store_with_fixture("batch-hide");
        let snap = store.snapshot_local().unwrap();
        let ids = vec!["demo-model".to_string(), "nao-existe".to_string()];
        let r = store
            .set_models_disabled("demo", &ids, true, &snap.hash)
            .unwrap();
        let saved = fs::read_to_string(&store.config_path).unwrap();
        assert!(saved.contains("// Exemplo de gateway"));
        assert!(saved.contains("// Exemplo de gateway compatível com Anthropic."));
        let doc = config_file::parse_config(&saved, &store.config_path).unwrap();
        assert_eq!(
            doc["providers"]["demo"]["models"]["demo-model"]["disabled"],
            serde_json::json!(true)
        );
        assert_eq!(
            doc["providers"]["demo"]["models"]["demo-model"]["name"],
            serde_json::json!("Demo Model"),
            "demais campos do modelo permanecem"
        );
        assert_eq!(
            doc["providers"]["demo"]["models"]["demo-model"]["limit"]["context"],
            serde_json::json!(128000)
        );
        let hidden = r
            .snapshot
            .summary
            .providers
            .iter()
            .find(|p| p.id == "demo")
            .unwrap()
            .models
            .iter()
            .filter(|m| m.disabled)
            .count();
        assert_eq!(hidden, 2);
        // um único backup para toda a operação em lote
        assert_eq!(store.list_backups().len(), 1);

        // mostrar de volta em lote
        let r2 = store
            .set_models_disabled(
                "demo",
                &["demo-model".to_string(), "demo-hidden".to_string()],
                false,
                &r.snapshot.hash,
            )
            .unwrap();
        let doc = config_file::parse_config(
            &fs::read_to_string(&store.config_path).unwrap(),
            &store.config_path,
        )
        .unwrap();
        assert_eq!(
            doc["providers"]["demo"]["models"]["demo-model"],
            serde_json::json!({"name": "Demo Model", "limit": {"context": 128000, "output": 16000}})
        );
        assert_eq!(
            doc["providers"]["demo"]["models"]["demo-hidden"],
            serde_json::json!({})
        );
        let _ = r2;
        assert_eq!(store.list_backups().len(), 2);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn lote_sem_mudancas_nao_cria_backup() {
        let (store, dir) = store_with_fixture("batch-noop");
        let snap = store.snapshot_local().unwrap();
        let before = fs::read_to_string(&store.config_path).unwrap();
        let r = store
            .set_models_disabled("demo", &["demo-hidden".to_string()], true, &snap.hash)
            .unwrap();
        assert_eq!(fs::read_to_string(&store.config_path).unwrap(), before);
        assert!(r.report.backup_path.is_none());
        assert_eq!(store.list_backups().len(), 0);
        // provedor inexistente é erro
        let err = store
            .set_models_disabled("nao-existe", &["x".to_string()], true, &snap.hash)
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::ProviderNotFound);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn exclui_varios_modelos_numa_unica_gravacao() {
        let (store, dir) = store_with_fixture("batch-delete");
        let snap = store.snapshot_local().unwrap();
        let ids = vec!["demo-model".to_string(), "demo-hidden".to_string()];
        let r = store.delete_models("demo", &ids, &snap.hash).unwrap();
        let saved = fs::read_to_string(&store.config_path).unwrap();
        let doc = config_file::parse_config(&saved, &store.config_path).unwrap();
        assert!(
            doc["providers"]["demo"].get("models").is_none(),
            "models vazio é removido"
        );
        assert!(
            doc["providers"]["claude-demo"]["models"]
                .get("claude-a")
                .is_some()
        );
        assert!(saved.contains("// Exemplo de gateway"));
        assert_eq!(r.removed.unwrap().models, 2);
        assert_eq!(store.list_backups().len(), 1);
        assert!(r.snapshot.summary.providers[0].models.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn exclui_lote_ignorando_inexistentes_e_respeitando_conflito() {
        let (store, dir) = store_with_fixture("batch-delete-2");
        let snap = store.snapshot_local().unwrap();
        // muda o arquivo por fora -> conflito
        let changed = fs::read_to_string(&store.config_path)
            .unwrap()
            .replace("Demo Gateway", "Outro");
        fs::write(&store.config_path, &changed).unwrap();
        let err = store
            .delete_models("demo", &["demo-model".to_string()], &snap.hash)
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Conflict);
        // com hash atualizado, remove só o que existe
        let snap2 = store.snapshot_local().unwrap();
        let r = store
            .delete_models(
                "demo",
                &["demo-model".to_string(), "fantasma".to_string()],
                &snap2.hash,
            )
            .unwrap();
        assert_eq!(r.removed.unwrap().models, 1);
        let doc = config_file::parse_config(
            &fs::read_to_string(&store.config_path).unwrap(),
            &store.config_path,
        )
        .unwrap();
        assert!(
            doc["providers"]["demo"]["models"]
                .get("demo-model")
                .is_none()
        );
        assert!(
            doc["providers"]["demo"]["models"]
                .get("demo-hidden")
                .is_some()
        );
        let _ = fs::remove_dir_all(dir);
    }
}
