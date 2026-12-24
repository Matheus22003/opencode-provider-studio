//! App nativo do OpenCode Provider Studio (egui/eframe): gerenciar provedores e
//! modelos do `opencode.jsonc` com botões, formulários, confirmações, backups e
//! recarregamento do OpenCode — sem navegador e sem servidor.

mod icons;
mod theme;
use icons::Icon;

use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, Stroke, Ui};
use studio_core::config_file::resolve_config_path;
use studio_core::domain::{MODEL_TYPES, ModelInput, ProviderInput, VariantInput, model_type_label};
use studio_core::store::{
    AccountInfo, BackupEntry, MutationResult, ProviderAccounts, ReloadResult, Snapshot, Store,
};
use studio_core::{ErrorCode, StudioError};

const APP_TITLE: &str = "OpenCode Provider Studio";
/// Quantos modelos aparecem por página num provedor (o resto fica nas páginas seguintes).
const MODEL_PAGE_SIZE: usize = 12;
const KNOWN_PACKAGES: &[&str] = &[
    "@opencode/ai/providers/openai-compatible",
    "@opencode/ai/providers/anthropic-compatible",
    "@opencode/ai/providers/openai-compatible/responses",
    "@opencode/ai/providers/openai",
    "@opencode/ai/providers/anthropic",
    "@opencode/ai/providers/google",
];

// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Enabled,
    Disabled,
}

#[derive(Debug, Clone)]
struct ToastMessage {
    kind: ToastKind,
    title: String,
    message: String,
    expires_at: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToastKind {
    Success,
    Error,
    Info,
}

struct HeaderEntry {
    key: String,
    value: String,
}

struct ProviderForm {
    editing: Option<String>,
    id: String,
    name: String,
    catalog: bool,
    package: String,
    base_url: String,
    env_text: String,
    headers: Vec<HeaderEntry>,
    body_text: String,
    error: Option<String>,
}

struct ModelForm {
    provider_id: String,
    provider_name: String,
    editing: Option<String>,
    id: String,
    name: String,
    kind: String,
    model_id: String,
    context: String,
    output: String,
    /// `0` = padrão, `1` = sim, `2` = não.
    tools_choice: u8,
    variants: Vec<(String, String)>,
    error: Option<String>,
}

struct ConfirmState {
    title: String,
    lines: Vec<String>,
    bullets: Vec<String>,
    confirm_label: String,
    danger: bool,
    /// Tipo da ação confirmada; a execução real acontece quando `confirmed`.
    action: ConfirmAction,
    error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ConfirmAction {
    DeleteProvider(String),
    DeleteModel(String, String),
    DeleteModels(String, Vec<String>),
    RestoreBackup(String),
}

/// Ações em lote sobre os modelos selecionados de um provedor.
enum BatchAction {
    Hide(Vec<String>),
    Show(Vec<String>),
    Delete(Vec<String>),
    Clear,
}

/// Como a recarga concluída deve ser anunciada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReloadNotice {
    /// Recarga automática depois de gravar: só avisa se falhar.
    Auto,
    /// Botão "Recarregar OpenCode": avisa sucesso e falha.
    Manual,
}

/// Mensagens que chegam das threads de fundo (recarga do OpenCode e contas do /connect).
enum BackgroundMsg {
    Reload {
        result: ReloadResult,
        notice: ReloadNotice,
    },
    Accounts(Option<Vec<ProviderAccounts>>),
}

enum Modal {
    None,
    Provider(ProviderForm),
    Model(ModelForm),
    DefaultModel {
        selected: String,
        error: Option<String>,
    },
    Backups {
        entries: Vec<BackupEntry>,
        config_dir: String,
    },
    Confirm(ConfirmState),
    RawError {
        message: String,
    },
}

struct Notice {
    text: String,
}

impl Clone for Notice {
    fn clone(&self) -> Self {
        Self {
            text: self.text.clone(),
        }
    }
}

// ---------------------------------------------------------------------------

struct StudioApp {
    store: Store,
    /// Cópia do contexto do egui, para threads de fundo pedirem repaint.
    ctx: Option<egui::Context>,
    /// Últimas contas do /connect conhecidas (consultadas em segundo plano).
    accounts: Vec<ProviderAccounts>,
    accounts_loading: bool,
    /// Se o app dispara `opencode reload` automaticamente depois de gravar.
    auto_reload: bool,
    reloading: bool,
    reload_again: bool,
    reload_again_notice: Option<ReloadNotice>,
    /// Uma gravação aconteceu e precisa disparar a recarga.
    wants_reload: bool,
    last_reload: Option<ReloadResult>,
    /// Modelos marcados para ações em lote: (provedor, modelo).
    selected: std::collections::HashSet<(String, String)>,
    bg_tx: std::sync::mpsc::Sender<BackgroundMsg>,
    bg_rx: std::sync::mpsc::Receiver<BackgroundMsg>,
    config_path_display: String,
    snapshot: Option<Snapshot>,
    load_error: Option<String>,
    filter: Filter,
    search: String,
    open: std::collections::HashSet<String>,
    show_all: std::collections::HashSet<String>,
    /// Página atual (0-based) de cada provedor com paginação de modelos.
    page: std::collections::HashMap<String, usize>,
    modal: Modal,
    toasts: Vec<ToastMessage>,
    notice: Option<Notice>,
    startup_done: bool,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut config_arg: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                print_help();
                return;
            }
            "--config" | "-c" => {
                i += 1;
                config_arg = args.get(i).cloned();
            }
            other if other.starts_with("--config=") => {
                config_arg = Some(other["--config=".len()..].to_string());
            }
            _ => {}
        }
        i += 1;
    }
    let config_path = resolve_config_path(config_arg.as_deref());
    // O Store nunca chama `opencode reload` durante a gravação: o app agenda a recarga
    // numa thread de fundo para a janela nunca travar esperando o processo externo.
    let auto_reload = !args.iter().any(|a| a == "--no-reload");
    let mut store = Store::new(config_path).with_no_reload(true);
    if args.iter().any(|a| a == "--no-backup") {
        store = store.with_backup(false);
    }
    if args.iter().any(|a| a == "--dry-run") {
        store = store.with_dry_run(true);
    }
    let (bg_tx, bg_rx) = std::sync::mpsc::channel();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_TITLE)
            .with_inner_size([1180.0, 860.0])
            .with_min_inner_size([760.0, 520.0]),
        ..Default::default()
    };
    let app = StudioApp {
        config_path_display: store.config_path.display().to_string(),
        store,
        ctx: None,
        accounts: Vec::new(),
        accounts_loading: false,
        auto_reload,
        reloading: false,
        reload_again: false,
        reload_again_notice: None,
        wants_reload: false,
        last_reload: None,
        selected: std::collections::HashSet::new(),
        bg_tx,
        bg_rx,
        snapshot: None,
        load_error: None,
        filter: Filter::All,
        search: String::new(),
        open: std::collections::HashSet::new(),
        show_all: std::collections::HashSet::new(),
        page: std::collections::HashMap::new(),
        modal: Modal::None,
        toasts: Vec::new(),
        notice: None,
        startup_done: false,
    };
    if let Err(error) = eframe::run_native(
        "opencode-provider-studio",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    ) {
        eprintln!("Não foi possível abrir a janela: {error}");
        std::process::exit(1);
    }
}

fn print_help() {
    println!(
        "OpenCode Provider Studio (nativo)\n\nUso:\n  opencode-provider-studio [opções]\n\nOpções:\n  -c, --config <caminho>   opencode.jsonc a editar (padrão: o global do usuário)\n      --no-backup          não criar backup .bak antes de gravar\n      --no-reload          não chamar `opencode reload` depois de gravar\n      --dry-run            simula as alterações sem gravar o arquivo\n  -h, --help               mostra esta ajuda"
    );
}

impl StudioApp {
    // ---------------- carregamento ----------------

    fn load(&mut self) {
        match self.store.snapshot_local() {
            Ok(mut snap) => {
                snap.accounts = self.accounts.clone();
                self.apply_snapshot(snap);
                self.load_error = None;
            }
            Err(error) => {
                self.snapshot = None;
                self.load_error = Some(if error.errors.is_empty() {
                    error.message
                } else {
                    error.errors.join(" ")
                });
            }
        }
    }

    /// Troca o snapshot atual, mantendo só os estados de UI que ainda fazem sentido
    /// (provedores expandidos, modelos à mostra e seleção em lote).
    fn apply_snapshot(&mut self, snap: Snapshot) {
        self.config_path_display = snap.path.display().to_string();
        let ids: std::collections::HashSet<String> = snap
            .summary
            .providers
            .iter()
            .map(|p| p.id.clone())
            .collect();
        self.open.retain(|id| ids.contains(id));
        self.show_all.retain(|id| ids.contains(id));
        self.page.retain(|id, _| ids.contains(id));
        self.selected.retain(|(provider_id, model_id)| {
            snap.summary
                .providers
                .iter()
                .any(|p| &p.id == provider_id && p.models.iter().any(|m| &m.id == model_id))
        });
        self.snapshot = Some(snap);
    }

    fn toast(&mut self, kind: ToastKind, title: impl Into<String>, message: impl Into<String>) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        let duration = if kind == ToastKind::Error { 10.0 } else { 4.5 };
        self.toasts.push(ToastMessage {
            kind,
            title: title.into(),
            message: message.into(),
            expires_at: now + duration,
        });
        while self.toasts.len() > 5 {
            self.toasts.remove(0);
        }
    }

    fn hash(&self) -> String {
        self.snapshot
            .as_ref()
            .map(|s| s.hash.clone())
            .unwrap_or_default()
    }

    /// Aplica uma mutação concluída: atualiza snapshot, mostra toast/notas e agenda a recarga.
    fn apply_mutation(&mut self, title: &str, mut result: MutationResult) {
        let report = result.report.clone();
        let mut lines: Vec<String> = Vec::new();
        if let Some(path) = &report.backup_path {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            lines.push(format!("Backup criado: {name}"));
        }
        lines.extend(report.notes.iter().cloned());
        result.snapshot.accounts = self.accounts.clone();
        self.apply_snapshot(result.snapshot);
        self.load_error = None;
        self.last_reload = None;
        self.toast(ToastKind::Success, title, lines.join("\n"));
        if !report.notes.is_empty() {
            self.notice = Some(Notice {
                text: report.notes.join(" "),
            });
        }
        if !self.store.dry_run && self.auto_reload {
            self.wants_reload = true;
        }
    }

    // ---------------- segundo plano (recarga e contas) ----------------

    /// Dispara `opencode reload` numa thread de fundo: a janela continua respondendo.
    fn spawn_reload(&mut self, notice: ReloadNotice) {
        if self.store.dry_run || !self.auto_reload {
            return;
        }
        if self.reloading {
            // Já existe uma recarga rodando: agenda outra para logo depois.
            self.reload_again = true;
            let pending = self.reload_again_notice.unwrap_or(ReloadNotice::Auto);
            self.reload_again_notice = Some(
                if notice == ReloadNotice::Manual || pending == ReloadNotice::Manual {
                    ReloadNotice::Manual
                } else {
                    ReloadNotice::Auto
                },
            );
            return;
        }
        self.reloading = true;
        let store = self.store.clone();
        let tx = self.bg_tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = store.reload_opencode();
            let _ = tx.send(BackgroundMsg::Reload { result, notice });
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
    }

    /// Consulta `opencode auth list` em segundo plano para o indicador de contas.
    fn refresh_accounts(&mut self) {
        if self.accounts_loading {
            return;
        }
        self.accounts_loading = true;
        let store = self.store.clone();
        let tx = self.bg_tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let accounts = store.refresh_accounts();
            let _ = tx.send(BackgroundMsg::Accounts(accounts));
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
    }

    /// Recolhe resultados das threads de fundo (não bloqueia).
    fn pump_background(&mut self) {
        while let Ok(msg) = self.bg_rx.try_recv() {
            match msg {
                BackgroundMsg::Reload { result, notice } => {
                    self.reloading = false;
                    self.last_reload = Some(result.clone());
                    match notice {
                        ReloadNotice::Auto => {
                            if !result.ok && !result.skipped {
                                self.toast(
                                    ToastKind::Error,
                                    "Gravado, mas a recarga falhou",
                                    format!(
                                        "Arquivo salvo. Rode \"opencode reload\" no terminal.\n{}",
                                        result.message
                                    ),
                                );
                            }
                        }
                        ReloadNotice::Manual => {
                            if result.ok {
                                self.toast(
                                    ToastKind::Success,
                                    "OpenCode recarregado",
                                    result.message.clone(),
                                );
                            } else {
                                self.toast(
                                    ToastKind::Error,
                                    "Recarga não concluída",
                                    format!(
                                        "{}\nRode /reload dentro do OpenCode ou verifique se o comando opencode está no PATH.",
                                        result.message
                                    ),
                                );
                            }
                        }
                    }
                    if self.reload_again {
                        self.reload_again = false;
                        let next = self
                            .reload_again_notice
                            .take()
                            .unwrap_or(ReloadNotice::Auto);
                        self.spawn_reload(next);
                    }
                }
                BackgroundMsg::Accounts(accounts) => {
                    self.accounts_loading = false;
                    if let Some(list) = accounts {
                        self.accounts = list;
                        if let Some(snap) = self.snapshot.as_mut() {
                            snap.accounts = self.accounts.clone();
                        }
                    }
                }
            }
        }
        if self.wants_reload && !self.store.dry_run && self.auto_reload {
            self.wants_reload = false;
            self.spawn_reload(ReloadNotice::Auto);
        }
    }

    /// Trata erro de mutação: conflito recarrega a lista e fecha o modal.
    fn handle_mutation_error(
        &mut self,
        error: &StudioError,
        modal_error_out: &mut Option<String>,
    ) -> bool {
        if error.code == ErrorCode::Conflict {
            self.load();
            self.modal = Modal::None;
            self.toast(
                ToastKind::Error,
                "O arquivo mudou enquanto você editava",
                error.message.clone(),
            );
            return true;
        }
        let text = if error.errors.is_empty() {
            error.message.clone()
        } else {
            error.errors.join("\n")
        };
        *modal_error_out = Some(text);
        false
    }

    /// Trata erro de uma ação direta (fora de modal): conflito recarrega, o resto vira toast.
    fn report_action_error(&mut self, error: StudioError, title: &str) {
        if error.code == ErrorCode::Conflict {
            self.load();
            self.toast(
                ToastKind::Error,
                "O arquivo mudou enquanto você editava",
                error.message,
            );
        } else {
            self.toast(ToastKind::Error, title, error.message);
        }
    }

    // ---------------- operações ----------------

    fn toggle_provider(&mut self, id: &str, enabled: bool) {
        let hash = self.hash();
        let name = self
            .snapshot
            .as_ref()
            .and_then(|s| s.summary.providers.iter().find(|p| p.id == id))
            .map(|p| p.name.clone())
            .unwrap_or_else(|| id.to_string());
        let title = if enabled {
            format!("Provedor \u{201c}{name}\u{201d} ativado")
        } else {
            format!("Provedor \u{201c}{name}\u{201d} desativado")
        };
        match self.store.set_provider_enabled(id, enabled, &hash) {
            Ok(result) => self.apply_mutation(&title, result),
            Err(error) => self.report_action_error(error, "Não foi possível alterar o provedor"),
        }
    }

    fn toggle_model_hidden(&mut self, provider_id: &str, model_id: &str, currently_disabled: bool) {
        let hash = self.hash();
        let title = if currently_disabled {
            format!("Modelo \u{201c}{model_id}\u{201d} voltou a aparecer")
        } else {
            format!("Modelo \u{201c}{model_id}\u{201d} ocultado")
        };
        match self
            .store
            .set_model_disabled(provider_id, model_id, !currently_disabled, &hash)
        {
            Ok(result) => self.apply_mutation(&title, result),
            Err(error) => self.report_action_error(error, "Não foi possível alterar o modelo"),
        }
    }

    // ---------------- seleção em lote ----------------

    /// Oculta ou mostra em lote (uma gravação, um backup, uma recarga).
    fn batch_hide(&mut self, provider_id: &str, ids: Vec<String>, hide: bool) {
        if ids.is_empty() {
            return;
        }
        let hash = self.hash();
        match self
            .store
            .set_models_disabled(provider_id, &ids, hide, &hash)
        {
            Ok(result) => {
                let n = ids.len();
                let title = if hide {
                    format!(
                        "{n} modelo{} ocultado{}",
                        if n == 1 { "" } else { "s" },
                        if n == 1 { "" } else { "s" }
                    )
                } else {
                    format!(
                        "{n} modelo{} voltou a aparecer",
                        if n == 1 { "" } else { "s" }
                    )
                };
                self.selected.retain(|(pid, _)| pid != provider_id);
                self.apply_mutation(&title, result);
            }
            Err(error) => self.report_action_error(error, "Não foi possível alterar os modelos"),
        }
    }

    fn submit_provider_form(&mut self, form: ProviderForm) {
        let mut error_out = None;
        let headers: Vec<(String, String)> = form
            .headers
            .iter()
            .map(|h| (h.key.clone(), h.value.clone()))
            .collect();
        let mut body = serde_json::Map::new();
        let raw_body = form.body_text.trim();
        if !raw_body.is_empty() {
            match serde_json::from_str::<serde_json::Value>(raw_body) {
                Ok(serde_json::Value::Object(map)) => body = map,
                Ok(_) => {
                    error_out = Some("O corpo extra deve ser um objeto JSON.".to_string());
                }
                Err(error) => {
                    error_out = Some(format!("JSON inválido no corpo extra: {error}"));
                }
            }
        }
        if error_out.is_none() {
            let input = ProviderInput {
                id: form.id.clone(),
                name: form.name.clone(),
                catalog: form.catalog,
                package: form.package.clone(),
                base_url: form.base_url.clone(),
                env: studio_core::domain::split_env_text(&form.env_text),
                headers,
                body,
            };
            let hash = self.hash();
            let result = match &form.editing {
                Some(id) => self.store.update_provider(id, &input, &hash),
                None => self.store.create_provider(&input, &hash),
            };
            match result {
                Ok(mutation) => {
                    let title = match &form.editing {
                        Some(_) => format!("Provedor \u{201c}{}\u{201d} salvo", input.name),
                        None => format!("Provedor \u{201c}{}\u{201d} adicionado", input.id.trim()),
                    };
                    if form.editing.is_none() {
                        self.open.insert(input.id.trim().to_string());
                    }
                    self.modal = Modal::None;
                    self.apply_mutation(&title, mutation);
                    return;
                }
                Err(error) => {
                    if self.handle_mutation_error(&error, &mut error_out) {
                        return;
                    }
                }
            }
        }
        let mut updated = form;
        updated.error = error_out;
        self.modal = Modal::Provider(updated);
    }

    fn submit_model_form(&mut self, form: ModelForm) {
        let mut error_out = None;
        let input = ModelInput {
            id: form.id.clone(),
            name: form.name.clone(),
            kind: form.kind.clone(),
            model_id: form.model_id.clone(),
            context: form.context.clone(),
            output: form.output.clone(),
            tools: match form.tools_choice {
                1 => Some(true),
                2 => Some(false),
                _ => None,
            },
            variants: form
                .variants
                .iter()
                .map(|(id, effort)| VariantInput {
                    id: id.clone(),
                    effort: effort.clone(),
                })
                .collect(),
        };
        let hash = self.hash();
        let result = match &form.editing {
            Some(model_id) => self
                .store
                .update_model(&form.provider_id, model_id, &input, &hash),
            None => self.store.add_model(&form.provider_id, &input, &hash),
        };
        match result {
            Ok(mutation) => {
                let title = match &form.editing {
                    Some(model_id) => format!("Modelo \u{201c}{model_id}\u{201d} salvo"),
                    None => format!("Modelo \u{201c}{}\u{201d} adicionado", input.id.trim()),
                };
                self.open.insert(form.provider_id.clone());
                self.modal = Modal::None;
                self.apply_mutation(&title, mutation);
            }
            Err(error) => {
                if self.handle_mutation_error(&error, &mut error_out) {
                    return;
                }
                let mut updated = form;
                updated.error = error_out;
                self.modal = Modal::Model(updated);
            }
        }
    }

    fn submit_confirm(&mut self, confirm: ConfirmState) {
        let mut error_out = None;
        let outcome: Result<Option<(String, MutationResult)>, StudioError> = match &confirm.action {
            ConfirmAction::DeleteProvider(id) => {
                let hash = self.hash();
                let name = self
                    .snapshot
                    .as_ref()
                    .and_then(|s| s.summary.providers.iter().find(|p| p.id == *id))
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| id.clone());
                self.store
                    .delete_provider(id, &hash)
                    .map(|r| Some((format!("Provedor \u{201c}{name}\u{201d} excluído"), r)))
            }
            ConfirmAction::DeleteModel(provider_id, model_id) => {
                let hash = self.hash();
                self.store
                    .delete_model(provider_id, model_id, &hash)
                    .map(|r| Some((format!("Modelo \u{201c}{model_id}\u{201d} excluído"), r)))
            }
            ConfirmAction::DeleteModels(provider_id, ids) => {
                let hash = self.hash();
                let n = ids.len();
                self.store.delete_models(provider_id, ids, &hash).map(|r| {
                    Some((
                        format!(
                            "{n} modelo{} excluído{}",
                            if n == 1 { "" } else { "s" },
                            if n == 1 { "" } else { "s" }
                        ),
                        r,
                    ))
                })
            }
            ConfirmAction::RestoreBackup(name) => {
                let hash = self.hash();
                self.store
                    .restore_backup(name, &hash)
                    .map(|r| Some((format!("Backup restaurado: {name}"), r)))
            }
        };
        match outcome {
            Ok(Some((title, mutation))) => {
                self.modal = Modal::None;
                self.apply_mutation(&title, mutation);
            }
            Ok(None) => {
                self.modal = Modal::None;
            }
            Err(error) => {
                if self.handle_mutation_error(&error, &mut error_out) {
                    return;
                }
                let mut updated = confirm;
                updated.error = error_out;
                self.modal = Modal::Confirm(updated);
            }
        }
    }

    fn submit_default_model(&mut self, selected: String) {
        let mut error_out = None;
        let hash = self.hash();
        match self.store.set_default_model(&selected, &hash) {
            Ok(mutation) => {
                let title = if selected.trim().is_empty() {
                    "Modelo padrão removido".to_string()
                } else {
                    format!("Modelo padrão definido: {}", selected.trim())
                };
                self.modal = Modal::None;
                self.apply_mutation(&title, mutation);
            }
            Err(error) => {
                if self.handle_mutation_error(&error, &mut error_out) {
                    return;
                }
                self.modal = Modal::DefaultModel {
                    selected,
                    error: error_out,
                };
            }
        }
    }
}

// ---------------------------------------------------------------------------
// eframe::App
// ---------------------------------------------------------------------------

impl eframe::App for StudioApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.startup_done {
            self.startup_done = true;
            self.ctx = Some(ctx.clone());
            self.load();
            self.refresh_accounts();
        }
        self.pump_background();
        // Remove toasts expirados
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        self.toasts.retain(|t| t.expires_at > now);
        if !self.toasts.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }

        // Atalho F5: reler arquivo
        if ctx.input(|i| i.key_pressed(egui::Key::F5)) {
            self.load();
        }
        // Esc: fecha modal; se não há modal, limpa a seleção em lote
        if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && matches!(self.modal, Modal::None)
            && !self.selected.is_empty()
        {
            self.selected.clear();
        }
        if self.modal_escape(ctx) {
            // já fechado
        }

        egui::CentralPanel::default()
            .frame(Frame::new().fill(theme::BG))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_space(8.0);
                        egui::Frame::new()
                            .inner_margin(Margin::symmetric(20, 0))
                            .show(ui, |ui| {
                                self.header_ui(ui);
                                ui.add_space(6.0);
                                self.meta_strip_ui(ui);
                                ui.add_space(6.0);
                                self.banners_ui(ui);
                                self.default_card_ui(ui);
                                self.toolbar_ui(ui);
                                self.providers_ui(ui);
                                self.footer_ui(ui);
                                ui.add_space(24.0);
                            });
                    });
            });

        self.modal_ui(ctx);
        self.toasts_ui(ctx);
    }
}

impl StudioApp {
    fn modal_escape(&mut self, ctx: &egui::Context) -> bool {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !matches!(self.modal, Modal::None) {
            self.modal = Modal::None;
            return true;
        }
        false
    }

    // ---------------- header ----------------

    fn header_ui(&mut self, ui: &mut Ui) {
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            // marca
            let (rect, _) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), theme::ACCENT);
            let stroke = Stroke::new(2.4_f32, Color32::WHITE);
            let y = rect.center().y;
            let x0 = rect.center().x - 8.0;
            ui.painter().line_segment(
                [egui::pos2(x0, y - 6.0), egui::pos2(x0 + 16.0, y - 6.0)],
                stroke,
            );
            ui.painter()
                .line_segment([egui::pos2(x0, y), egui::pos2(x0 + 10.0, y)], stroke);
            ui.painter().line_segment(
                [egui::pos2(x0, y + 6.0), egui::pos2(x0 + 13.0, y + 6.0)],
                stroke,
            );

            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(APP_TITLE)
                        .font(theme::title_font())
                        .strong()
                        .color(theme::TEXT),
                );
                ui.label(
                    RichText::new("Provedores e modelos do OpenCode, sem editar JSON na mão")
                        .font(theme::small_font())
                        .color(theme::TEXT_MUTED),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // atualizar (reler)
                let refresh = icons::icon_button(
                    ui,
                    Icon::Refresh,
                    "Reler o arquivo de configuração do disco",
                );
                if refresh.clicked() {
                    self.load();
                    self.refresh_accounts();
                    self.toast(
                        ToastKind::Info,
                        "Lista atualizada",
                        "O arquivo foi relido agora.",
                    );
                }

                if !self.store.dry_run && self.auto_reload {
                    if self.reloading {
                        ui.add(
                            egui::Button::new(
                                RichText::new("Recarregando…")
                                    .font(theme::small_font())
                                    .color(theme::TEXT_MUTED),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE),
                        )
                        .on_hover_text("Executando `opencode reload` em segundo plano");
                        ui.add(egui::Spinner::new().size(14.0).color(theme::ACCENT_HOVER));
                    } else {
                        let failed = self
                            .last_reload
                            .as_ref()
                            .is_some_and(|r| !r.ok && !r.skipped);
                        let reload = ui
                            .add(
                                egui::Button::new(
                                    RichText::new(if failed {
                                        "Recarregar OpenCode (falhou)"
                                    } else {
                                        "Recarregar OpenCode"
                                    })
                                    .font(theme::small_font())
                                    .color(if failed { theme::RED } else { theme::TEXT_MUTED }),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE),
                            )
                            .on_hover_text(match (&self.last_reload, failed) {
                                (Some(result), true) => format!(
                                    "A última recarga falhou: {}\nClique para tentar de novo (roda em segundo plano).",
                                    result.message
                                ),
                                _ => "Executa `opencode reload` em segundo plano, sem travar a janela".to_string(),
                            });
                        if reload.clicked() {
                            self.spawn_reload(ReloadNotice::Manual);
                        }
                    }
                }

                let backups = ui
                    .add(
                        egui::Button::new(
                            RichText::new("Backups")
                                .font(theme::small_font())
                                .color(theme::TEXT_MUTED),
                        )
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE),
                    )
                    .on_hover_text("Cópias criadas antes de cada gravação");
                if backups.clicked() {
                    let entries = self.store.list_backups();
                    self.modal = Modal::Backups {
                        entries,
                        config_dir: self.store.config_dir().display().to_string(),
                    };
                }
            });
        });
    }

    // ---------------- meta strip ----------------

    fn meta_strip_ui(&mut self, ui: &mut Ui) {
        let text = match &self.snapshot {
            Some(snap) if !snap.exists => {
                "O arquivo ainda não existe — ele será criado na primeira gravação.".to_string()
            }
            Some(_) => {
                if self.reloading {
                    "Recarregando o OpenCode em segundo plano — pode continuar usando.".to_string()
                } else if self
                    .last_reload
                    .as_ref()
                    .is_some_and(|r| !r.ok && !r.skipped)
                {
                    "Arquivo salvo, mas o OpenCode não recarregou. Rode `opencode reload` ou use /reload dentro dele.".to_string()
                } else {
                    "Lido do arquivo. Cada gravação cria backup e recarrega o OpenCode.".to_string()
                }
            }
            None => "Falha ao ler a configuração.".to_string(),
        };
        let path = self.config_path_display.clone();
        Frame::new()
            .fill(theme::BG_ELEV)
            .stroke(Stroke::new(1.0_f32, theme::BORDER))
            .corner_radius(CornerRadius::same(7))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("ARQUIVO")
                            .font(theme::tiny_font())
                            .strong()
                            .color(theme::TEXT_FAINT),
                    );
                    ui.label(
                        RichText::new(shorten_middle(&path, 78))
                            .font(theme::mono_font(12.0))
                            .color(theme::TEXT),
                    )
                    .on_hover_text(&path);
                    if icons::icon_text_button(ui, Icon::Copy, "Copiar caminho").clicked() {
                        ui.ctx().copy_text(path.clone());
                        self.toast(ToastKind::Info, "Caminho copiado", path.clone());
                    }
                    ui.label(RichText::new("·").color(theme::BORDER_STRONG));
                    ui.label(
                        RichText::new(text)
                            .font(theme::small_font())
                            .color(theme::TEXT_MUTED),
                    );
                });
            });
    }

    fn banners_ui(&mut self, ui: &mut Ui) {
        if let Some(error) = self.load_error.clone() {
            Frame::new()
                .fill(theme::RED_SOFT)
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x7f, 0x35, 0x3a)))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("Não foi possível ler a configuração.")
                                .strong()
                                .color(theme::TEXT),
                        );
                        ui.label(RichText::new(&error).color(Color32::from_rgb(0xfe, 0xca, 0xca)));
                        if ui.button("Tentar de novo").clicked() {
                            self.load();
                        }
                    });
                });
            ui.add_space(6.0);
        }
        if let Some(notice) = self.notice.clone() {
            Frame::new()
                .fill(theme::AMBER_SOFT)
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x7a, 0x5a, 0x16)))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(&notice.text)
                                .font(theme::small_font())
                                .color(Color32::from_rgb(0xfd, 0xe6, 0x8a)),
                        );
                        if ui.link(RichText::new("OK").color(theme::AMBER)).clicked() {
                            self.notice = None;
                        }
                    });
                });
            ui.add_space(6.0);
        }
    }

    // ---------------- default model card ----------------

    fn default_card_ui(&mut self, ui: &mut Ui) {
        let Some(snap) = &self.snapshot else { return };
        let default_value = snap.summary.default_model.clone();
        let enabled_count = snap.summary.providers.len();
        Frame::new()
            .fill(theme::BG_ELEV)
            .stroke(Stroke::new(1.0_f32, theme::BORDER))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("MODELO PADRÃO PARA NOVAS SESSÕES")
                                .font(theme::tiny_font())
                                .strong()
                                .color(theme::TEXT_FAINT),
                        );
                        if default_value.is_empty() {
                            ui.label(
                                RichText::new("Nenhum modelo padrão definido")
                                    .italics()
                                    .color(theme::TEXT_FAINT),
                            );
                        } else {
                            ui.label(
                                RichText::new(&default_value)
                                    .font(theme::mono_font(13.5))
                                    .color(theme::TEXT),
                            );
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let btn = ui
                            .add_enabled(
                                enabled_count > 0,
                                egui::Button::new(
                                    RichText::new("Escolher modelo padrão")
                                        .font(theme::small_font())
                                        .color(theme::TEXT_MUTED),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE),
                            )
                            .on_hover_text("Define o campo model do opencode.jsonc");
                        if btn.clicked() {
                            self.modal = Modal::DefaultModel {
                                selected: default_value.clone(),
                                error: None,
                            };
                        }
                    });
                });
            });
    }

    // ---------------- toolbar ----------------

    fn toolbar_ui(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 380.0).clamp(180.0, 420.0);
            let search = egui::TextEdit::singleline(&mut self.search)
                .hint_text("Buscar provedor ou modelo…")
                .desired_width(width)
                .frame(false)
                .margin(Margin::symmetric(8, 6));
            Frame::new()
                .fill(theme::BG_ELEV)
                .stroke(Stroke::new(1.0_f32, theme::BORDER))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(4, 0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(4.0);
                        icons::icon(ui, Icon::Search, theme::TEXT_FAINT, 16.0);
                        ui.add(search);
                    });
                });

            ui.add_space(4.0);
            let counts = self.counts();
            for (filter, label, count) in [
                (Filter::All, "Todos", counts.0),
                (Filter::Enabled, "Ativos", counts.1),
                (Filter::Disabled, "Desativados", counts.2),
            ] {
                let active = self.filter == filter;
                let button = egui::Button::new(
                    RichText::new(format!("{label}  {count}"))
                        .font(theme::small_font())
                        .color(if active {
                            theme::TEXT
                        } else {
                            theme::TEXT_MUTED
                        }),
                )
                .fill(if active {
                    theme::BG_SOFT
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(if active {
                    Stroke::new(1.0_f32, theme::BORDER_STRONG)
                } else {
                    Stroke::NONE
                });
                if ui.add(button).clicked() {
                    self.filter = filter;
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let add = egui::Button::new(
                    RichText::new("  +  Adicionar provedor ")
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(theme::ACCENT)
                .stroke(Stroke::new(1.0_f32, theme::ACCENT));
                if ui.add(add).clicked() {
                    self.modal = Modal::Provider(ProviderForm::new(None));
                }
            });
        });
    }

    fn counts(&self) -> (usize, usize, usize) {
        let Some(snap) = &self.snapshot else {
            return (0, 0, 0);
        };
        let all = snap.summary.providers.len();
        let enabled = snap.summary.providers.iter().filter(|p| p.enabled).count();
        (all, enabled, all - enabled)
    }

    fn visible_indices(&self) -> Vec<usize> {
        let Some(snap) = &self.snapshot else {
            return Vec::new();
        };
        let query = self.search.trim().to_lowercase();
        let packages: Vec<&'static str> = KNOWN_PACKAGES.to_vec();
        let _ = packages;
        snap.summary
            .providers
            .iter()
            .enumerate()
            .filter(|(_, provider)| {
                if self.filter == Filter::Enabled && !provider.enabled {
                    return false;
                }
                if self.filter == Filter::Disabled && provider.enabled {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                provider.id.to_lowercase().contains(&query)
                    || provider.name.to_lowercase().contains(&query)
                    || provider.base_url.to_lowercase().contains(&query)
                    || provider.package.to_lowercase().contains(&query)
                    || provider
                        .env
                        .iter()
                        .any(|e| e.to_lowercase().contains(&query))
                    || provider.models.iter().any(|m| {
                        m.id.to_lowercase().contains(&query)
                            || m.name.to_lowercase().contains(&query)
                    })
            })
            .map(|(index, _)| index)
            .collect()
    }

    // ---------------- providers ----------------

    fn providers_ui(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        let Some(snap) = self.snapshot.clone() else {
            return;
        };
        let provider_count = snap.summary.providers.len();
        if provider_count == 0 && self.load_error.is_none() {
            Frame::new()
                .stroke(Stroke::new(1.0_f32, theme::BORDER_STRONG))
                .corner_radius(CornerRadius::same(9))
                .inner_margin(Margin::symmetric(24, 40))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("Nenhum provedor personalizado ainda").font(theme::heading_font()).strong());
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Adicione um provedor em providers (nome, pacote, URL e modelos) ou conecte um provedor do catálogo pelo /connect do OpenCode.")
                                .font(theme::small_font())
                                .color(theme::TEXT_MUTED),
                        );
                        ui.add_space(12.0);
                        let add = egui::Button::new(RichText::new("+  Adicionar provedor").strong().color(Color32::WHITE))
                            .fill(theme::ACCENT)
                            .stroke(Stroke::new(1.0_f32, theme::ACCENT));
                        if ui.add(add).clicked() {
                            self.modal = Modal::Provider(ProviderForm::new(None));
                        }
                    });
                });
            return;
        }
        if self.load_error.is_some() {
            return;
        }

        let indices = self.visible_indices();
        if indices.is_empty() {
            Frame::new()
                .stroke(Stroke::new(1.0_f32, theme::BORDER_STRONG))
                .corner_radius(CornerRadius::same(9))
                .inner_margin(Margin::symmetric(24, 32))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Nenhum provedor combina com esse filtro")
                                .font(theme::heading_font())
                                .strong(),
                        );
                        ui.add_space(4.0);
                        let text = if self.search.trim().is_empty() {
                            "Escolha outro filtro acima.".to_string()
                        } else {
                            format!(
                                "Nada encontrado para \u{201c}{}\u{201d}.",
                                self.search.trim()
                            )
                        };
                        ui.label(
                            RichText::new(text)
                                .font(theme::small_font())
                                .color(theme::TEXT_MUTED),
                        );
                    });
                });
            return;
        }

        for index in indices {
            let provider = snap.summary.providers[index].clone();
            self.provider_card_ui(ui, &provider, &snap);
            ui.add_space(10.0);
        }
    }

    fn provider_card_ui(
        &mut self,
        ui: &mut Ui,
        provider: &studio_core::domain::ProviderSummary,
        snap: &Snapshot,
    ) {
        let is_open = self.open.contains(&provider.id);
        let card_fill = theme::BG_ELEV;
        let border = Stroke::new(
            1.0_f32,
            if is_open {
                theme::BORDER_STRONG
            } else {
                theme::BORDER
            },
        );
        let response = Frame::new()
            .fill(card_fill)
            .stroke(border)
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                // cabeçalho
                ui.horizontal(|ui| {
                    let chev = if is_open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    };
                    if icons::icon_button(ui, chev, if is_open { "Recolher" } else { "Expandir" })
                        .clicked()
                    {
                        toggle_set(&mut self.open, &provider.id);
                    }
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&provider.name)
                                        .font(theme::heading_font())
                                        .strong()
                                        .color(if provider.enabled {
                                            theme::TEXT
                                        } else {
                                            theme::TEXT_MUTED
                                        }),
                                )
                                .sense(egui::Sense::click()),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&provider.id)
                                        .font(theme::mono_font(11.0))
                                        .color(theme::TEXT_FAINT),
                                )
                                .sense(egui::Sense::click()),
                            );
                            if provider.enabled {
                                badge(ui, "Ativo", theme::GREEN, theme::GREEN_SOFT);
                            } else if provider.denied_by == Some("policy") {
                                badge(ui, "Desativado (política)", theme::RED, theme::RED_SOFT);
                            } else {
                                badge(ui, "Desativado", theme::RED, theme::RED_SOFT);
                            }
                            if provider.catalog {
                                badge(
                                    ui,
                                    "Catálogo embutido",
                                    theme::ACCENT_HOVER,
                                    theme::ACCENT_SOFT,
                                );
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            if !provider.package.is_empty() {
                                let short = studio_core::text::short_package(&provider.package);
                                ui.label(
                                    RichText::new(short)
                                        .font(theme::tiny_font())
                                        .background_color(theme::BG_SOFT)
                                        .color(theme::TEXT_MUTED),
                                )
                                .on_hover_text(&provider.package);
                            }
                            if !provider.base_url.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&provider.base_url)
                                            .font(theme::mono_font(11.5))
                                            .color(theme::TEXT_MUTED),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&provider.base_url);
                            } else if provider.catalog {
                                ui.label(
                                    RichText::new("Endpoint do catálogo do OpenCode")
                                        .font(theme::small_font())
                                        .color(theme::TEXT_MUTED),
                                );
                            }
                            let hidden_count =
                                provider.models.iter().filter(|m| m.disabled).count();
                            let model_text = if hidden_count > 0 {
                                format!(
                                    "{} modelos ({} oculto{})",
                                    provider.models.len(),
                                    hidden_count,
                                    if hidden_count == 1 { "" } else { "s" }
                                )
                            } else if provider.models.len() == 1 {
                                "1 modelo".to_string()
                            } else {
                                format!("{} modelos", provider.models.len())
                            };
                            ui.label(
                                RichText::new(model_text)
                                    .font(theme::small_font())
                                    .color(theme::TEXT_MUTED),
                            );
                            if provider.env.is_empty() {
                                badge(ui, "sem env", theme::AMBER, theme::AMBER_SOFT);
                            } else {
                                ui.label(
                                    RichText::new(provider.env.join(", "))
                                        .font(theme::mono_font(11.5))
                                        .color(theme::TEXT_MUTED),
                                )
                                .on_hover_text(format!(
                                    "Variáveis de ambiente: {}",
                                    provider.env.join(", ")
                                ));
                            }
                            if let Some(accounts) =
                                snap.accounts.iter().find(|a| a.provider_id == provider.id)
                                && !accounts.accounts.is_empty()
                            {
                                ui.label(
                                    RichText::new(format!(
                                        "{} conta{} no /connect",
                                        accounts.accounts.len(),
                                        if accounts.accounts.len() == 1 {
                                            ""
                                        } else {
                                            "s"
                                        }
                                    ))
                                    .font(theme::tiny_font())
                                    .color(theme::TEXT_MUTED),
                                )
                                .on_hover_text("Conexões salvas no /connect do OpenCode");
                            }
                        });
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Excluir
                        if icons::icon_button(ui, Icon::Trash, "Excluir provedor").clicked() {
                            self.modal = Modal::Confirm(confirm_delete_provider(provider));
                        }
                        // Editar
                        if icons::icon_button(ui, Icon::Pencil, "Editar provedor").clicked() {
                            self.modal = Modal::Provider(ProviderForm::edit(provider));
                        }
                        // interruptor
                        let switch = Switch::new(provider.enabled);
                        let mut clicked = false;
                        ui.allocate_ui(egui::vec2(40.0, 24.0), |ui| {
                            let resp = ui.add(switch);
                            clicked = resp.clicked();
                            if let Some(hover) = resp.hover_pos() {
                                let _ = hover;
                            }
                        });
                        if clicked {
                            self.toggle_provider(&provider.id, !provider.enabled);
                        }
                    });
                });

                if is_open {
                    ui.add_space(4.0);
                    ui.separator();
                    self.provider_body_ui(ui, provider, snap);
                }
            });
        // Clique no cartão alterna expansão (fora de botões)
        let _ = response;
    }

    fn provider_body_ui(
        &mut self,
        ui: &mut Ui,
        provider: &studio_core::domain::ProviderSummary,
        snap: &Snapshot,
    ) {
        if !provider.enabled && provider.denied_by == Some("policy") {
            let resource = provider
                .policy_resource
                .clone()
                .unwrap_or_else(|| "*".into());
            Frame::new()
                .fill(theme::AMBER_SOFT)
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x7a, 0x5a, 0x16)))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "Bloqueado por uma política ampla (provider.use → {resource}). Ao ligar o provedor, o Studio acrescenta uma exceção \"allow\" para ele no fim da lista de políticas."
                        ))
                        .font(theme::small_font())
                        .color(Color32::from_rgb(0xfd, 0xe6, 0x8a)),
                    );
                });
            ui.add_space(6.0);
        }

        // Grade de detalhes
        let kv: Vec<(&str, String, bool)> = vec![
            (
                "PACOTE",
                if provider.package.is_empty() {
                    if provider.catalog {
                        "(catálogo embutido)".into()
                    } else {
                        "—".into()
                    }
                } else {
                    provider.package.clone()
                },
                provider.package.is_empty(),
            ),
            (
                "URL BASE",
                if provider.base_url.is_empty() {
                    "—".into()
                } else {
                    provider.base_url.clone()
                },
                provider.base_url.is_empty(),
            ),
            (
                "ENV",
                if provider.env.is_empty() {
                    "—".into()
                } else {
                    provider.env.join(", ")
                },
                provider.env.is_empty(),
            ),
            (
                "CONEXÕES NO /CONNECT",
                account_summary(snap, &provider.id),
                account_summary(snap, &provider.id) == "—",
            ),
            (
                "CABEÇALHOS HTTP EXTRAS",
                if provider.headers.is_empty() {
                    "—".into()
                } else {
                    provider
                        .headers
                        .iter()
                        .map(|(k, _)| k.clone())
                        .collect::<Vec<_>>()
                        .join(", ")
                },
                provider.headers.is_empty(),
            ),
            (
                "CORPO EXTRA",
                if provider.body.is_empty() {
                    "—".into()
                } else {
                    provider.body.keys().cloned().collect::<Vec<_>>().join(", ")
                },
                provider.body.is_empty(),
            ),
        ];
        ui.add_space(6.0);
        let column_width = ((ui.available_width() - 2.0 * 18.0) / 3.0).max(120.0);
        egui::Grid::new(format!("kv-{}", provider.id))
            .num_columns(3)
            .spacing([18.0, 12.0])
            .min_col_width(column_width)
            .max_col_width(column_width)
            .show(ui, |ui| {
                for (index, (label, value, muted)) in kv.iter().enumerate() {
                    ui.vertical(|ui| {
                        ui.set_width(column_width);
                        ui.label(
                            RichText::new(*label)
                                .font(theme::tiny_font())
                                .strong()
                                .color(theme::TEXT_FAINT),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(value).font(theme::mono_font(11.5)).color(
                                    if *muted {
                                        theme::TEXT_FAINT
                                    } else {
                                        theme::TEXT
                                    },
                                ),
                            )
                            .wrap(),
                        );
                    });
                    if index % 3 == 2 {
                        ui.end_row();
                    }
                }
            });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let hidden_count = provider.models.iter().filter(|m| m.disabled).count();
            let title = if hidden_count > 0 {
                format!(
                    "Modelos ({}) · {} oculto{}",
                    provider.models.len(),
                    hidden_count,
                    if hidden_count == 1 { "" } else { "s" }
                )
            } else {
                format!("Modelos ({})", provider.models.len())
            };
            ui.label(
                RichText::new(title.to_uppercase())
                    .font(theme::small_font())
                    .strong()
                    .color(theme::TEXT_MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("+ Adicionar modelo").font(theme::small_font()),
                        )
                        .fill(theme::BG_SOFT),
                    )
                    .clicked()
                {
                    self.modal = Modal::Model(ModelForm::new(provider, None));
                }
            });
        });
        ui.add_space(4.0);

        if provider.models.is_empty() {
            Frame::new()
                .fill(theme::BG_ELEV)
                .stroke(Stroke::new(1.0_f32, theme::BORDER))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(12, 12))
                .show(ui, |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Nenhum modelo em providers.{}.models. Use “Adicionar modelo”.",
                                provider.id
                            ))
                            .font(theme::small_font())
                            .color(theme::TEXT_FAINT),
                        );
                    });
                });
            return;
        }

        // Paginação: 12 por página; provedores pequenos mostram tudo de uma vez.
        // `show_all` (antigo link "Mostrar todos") continua valendo como "sem paginação".
        let total = provider.models.len();
        let pages = total.div_ceil(MODEL_PAGE_SIZE).max(1);
        let show_all = self.show_all.contains(&provider.id) || total <= MODEL_PAGE_SIZE;
        let mut page = if show_all {
            0
        } else {
            (*self.page.get(&provider.id).unwrap_or(&0)).min(pages - 1)
        };
        let start = if show_all { 0 } else { page * MODEL_PAGE_SIZE };
        let shown = if show_all { total } else { MODEL_PAGE_SIZE };
        let shown_models: Vec<&studio_core::domain::ModelSummary> =
            provider.models.iter().skip(start).take(shown).collect();
        let shown_ids: Vec<String> = shown_models.iter().map(|m| m.id.clone()).collect();
        let all_ids: Vec<String> = provider.models.iter().map(|m| m.id.clone()).collect();
        let selected_ids: Vec<String> = self
            .selected
            .iter()
            .filter(|(pid, mid)| pid == &provider.id && shown_ids.contains(mid))
            .map(|(_, mid)| mid.clone())
            .collect();
        let selected_count = selected_ids.len();
        let all_selected = selected_count == shown_ids.len();
        let some_selected = selected_count > 0 && !all_selected;
        let total_selected = self
            .selected
            .iter()
            .filter(|(pid, mid)| pid == &provider.id && all_ids.contains(mid))
            .count();

        // Paginação acima da lista (sempre visível, mesmo com 80+ modelos) e opção de mostrar tudo.
        let mut new_page: Option<usize> = None;
        let mut show_all_clicked = false;
        let mut paginate_clicked = false;
        if total > MODEL_PAGE_SIZE {
            Frame::new()
                .fill(theme::BG)
                .stroke(Stroke::new(1.0_f32, theme::BORDER))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if show_all {
                            ui.label(
                                RichText::new(format!("Mostrando todos os {total} modelos"))
                                    .font(theme::small_font())
                                    .color(theme::TEXT_MUTED),
                            );
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!(
                                            "Voltar à paginação ({pages} páginas)"
                                        ))
                                        .font(theme::tiny_font()),
                                    )
                                    .fill(Color32::TRANSPARENT),
                                )
                                .clicked()
                            {
                                paginate_clicked = true;
                            }
                        } else {
                            let first = start + 1;
                            let last = (start + shown_ids.len()).min(total);
                            ui.label(
                                RichText::new(format!(
                                    "Mostrando {first}–{last} de {total} modelos"
                                ))
                                .font(theme::small_font())
                                .color(theme::TEXT_MUTED),
                            );
                            ui.label(
                                RichText::new(format!("· página {} de {pages}", page + 1))
                                    .font(theme::small_font())
                                    .color(theme::TEXT_FAINT),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(format!("Mostrar todos ({total})"))
                                                    .font(theme::tiny_font()),
                                            )
                                            .fill(theme::BG_SOFT),
                                        )
                                        .on_hover_text(
                                            "Desliga a paginação deste provedor e lista todos os modelos de uma vez",
                                        )
                                        .clicked()
                                    {
                                        show_all_clicked = true;
                                    }
                                    let next = ui.add_enabled(
                                        page + 1 < pages,
                                        egui::Button::new(
                                            RichText::new("Próxima ›").font(theme::tiny_font()),
                                        )
                                        .fill(theme::BG_SOFT),
                                    );
                                    if next.clicked() && page + 1 < pages {
                                        new_page = Some(page + 1);
                                    }
                                    let prev = ui.add_enabled(
                                        page > 0,
                                        egui::Button::new(
                                            RichText::new("‹ Anterior").font(theme::tiny_font()),
                                        )
                                        .fill(theme::BG_SOFT),
                                    );
                                    if prev.clicked() && page > 0 {
                                        new_page = Some(page - 1);
                                    }
                                    let mut jump = page;
                                    egui::ComboBox::from_id_salt(("page-pick", &provider.id))
                                        .selected_text(format!("Página {} de {pages}", page + 1))
                                        .width(150.0)
                                        .show_ui(ui, |ui| {
                                            for p in 0..pages {
                                                let first = p * MODEL_PAGE_SIZE + 1;
                                                let last =
                                                    ((p + 1) * MODEL_PAGE_SIZE).min(total);
                                                ui.selectable_value(
                                                    &mut jump,
                                                    p,
                                                    format!("Página {} ({first}–{last})", p + 1),
                                                );
                                            }
                                        });
                                    if jump != page {
                                        new_page = Some(jump);
                                    }
                                },
                            );
                        }
                    });
                });
            ui.add_space(4.0);
        }

        // Barra de seleção em lote: marcar todos os visíveis + ações
        let mut batch_action: Option<BatchAction> = None;
        Frame::new()
            .fill(theme::BG)
            .stroke(Stroke::new(1.0_f32, theme::BORDER))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let mut select_all = all_selected;
                    let scope = if show_all {
                        format!("os {total} modelos")
                    } else {
                        format!("os {} modelos desta página", shown_ids.len())
                    };
                    let resp = ui
                        .add(Checkbox::new(&mut select_all).partial(some_selected))
                        .on_hover_text(if all_selected {
                            format!("Desmarcar {scope}")
                        } else {
                            format!("Marcar {scope}")
                        });
                    if resp.changed() {
                        if select_all {
                            for id in &shown_ids {
                                self.selected.insert((provider.id.clone(), id.clone()));
                            }
                        } else {
                            self.selected.retain(|(pid, mid)| {
                                pid != &provider.id || !shown_ids.contains(mid)
                            });
                        }
                    }
                    ui.label(
                        RichText::new(if selected_count == 0 {
                            if total_selected > 0 {
                                format!(
                                    "{total_selected} selecionado{} em outra página",
                                    if total_selected == 1 { "" } else { "s" }
                                )
                            } else {
                                "Selecionar em lote".to_string()
                            }
                        } else if total_selected != selected_count {
                            format!(
                                "{selected_count} de {} nesta página · {total_selected} no total",
                                shown_ids.len()
                            )
                        } else {
                            format!(
                                "{selected_count} de {} selecionado{}",
                                shown_ids.len(),
                                if selected_count == 1 { "" } else { "s" }
                            )
                        })
                        .font(theme::small_font())
                        .color(if total_selected == 0 {
                            theme::TEXT_FAINT
                        } else {
                            theme::ACCENT_HOVER
                        }),
                    );

                    if total_selected > 0 {
                        // Os botões agem sobre TODOS os selecionados do provedor (inclusive de outras páginas);
                        // o diálogo de exclusão lista todos.
                        let all_selected_ids: Vec<String> = self
                            .selected
                            .iter()
                            .filter(|(pid, mid)| pid == &provider.id && all_ids.contains(mid))
                            .map(|(_, mid)| mid.clone())
                            .collect();
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let delete_btn = egui::Button::new(
                                RichText::new(format!("Excluir ({total_selected})"))
                                    .font(theme::tiny_font())
                                    .color(Color32::from_rgb(0xfc, 0xa5, 0xa5)),
                            )
                            .fill(theme::RED_SOFT)
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x7f, 0x35, 0x3a)));
                            if ui
                                .add(delete_btn)
                                .on_hover_text(
                                    "Excluir todos os modelos selecionados deste provedor",
                                )
                                .clicked()
                            {
                                batch_action = Some(BatchAction::Delete(all_selected_ids.clone()));
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Mostrar").font(theme::tiny_font()),
                                    )
                                    .fill(theme::BG_SOFT),
                                )
                                .on_hover_text("Tirar o disabled: true dos selecionados")
                                .clicked()
                            {
                                batch_action = Some(BatchAction::Show(all_selected_ids.clone()));
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Ocultar").font(theme::tiny_font()),
                                    )
                                    .fill(theme::BG_SOFT),
                                )
                                .on_hover_text("Marcar os selecionados como disabled: true")
                                .clicked()
                            {
                                batch_action = Some(BatchAction::Hide(all_selected_ids.clone()));
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Limpar").font(theme::tiny_font()),
                                    )
                                    .fill(Color32::TRANSPARENT),
                                )
                                .on_hover_text("Limpar a seleção deste provedor")
                                .clicked()
                            {
                                batch_action = Some(BatchAction::Clear);
                            }
                        });
                    }
                });
            });
        ui.add_space(4.0);

        let mut edit_request: Option<String> = None;
        Frame::new()
            .fill(theme::BG_ELEV)
            .stroke(Stroke::new(1.0_f32, theme::BORDER))
            .corner_radius(CornerRadius::same(7))
            .inner_margin(Margin::symmetric(2, 2))
            .show(ui, |ui| {
                for (index, model) in shown_models.iter().enumerate() {
                    if index > 0 {
                        ui.separator();
                    }
                    let key = (provider.id.clone(), model.id.clone());
                    let mut checked = self.selected.contains(&key);
                    let edit_clicked = self.model_row_ui(ui, provider, model, &mut checked);
                    if edit_clicked {
                        edit_request = Some(model.id.clone());
                    }
                    if checked != self.selected.contains(&key) {
                        if checked {
                            self.selected.insert(key);
                        } else {
                            self.selected.remove(&key);
                        }
                    }
                }
            });
        if let Some(model_id) = edit_request {
            let model = provider.models.iter().find(|m| m.id == model_id);
            if let Some(model) = model {
                self.modal = Modal::Model(ModelForm::new(provider, Some(model)));
            }
        }
        if show_all_clicked {
            self.show_all.insert(provider.id.clone());
        }
        if paginate_clicked {
            self.show_all.remove(&provider.id);
            self.page.insert(provider.id.clone(), 0);
        }
        if let Some(action) = batch_action {
            match action {
                BatchAction::Hide(ids) => self.batch_hide(&provider.id, ids, true),
                BatchAction::Show(ids) => self.batch_hide(&provider.id, ids, false),
                BatchAction::Delete(ids) => {
                    if !ids.is_empty() {
                        self.modal = Modal::Confirm(confirm_delete_models(provider, &ids));
                    }
                }
                BatchAction::Clear => {
                    self.selected.retain(|(pid, _)| pid != &provider.id);
                }
            }
        }
        if let Some(target) = new_page {
            page = target;
            self.page.insert(provider.id.clone(), page);
        }
    }

    /// Desenha uma linha de modelo. Devolve `true` se o lápis foi clicado (editar).
    fn model_row_ui(
        &mut self,
        ui: &mut Ui,
        provider: &studio_core::domain::ProviderSummary,
        model: &studio_core::domain::ModelSummary,
        checked: &mut bool,
    ) -> bool {
        let fill = if *checked {
            Color32::from_rgb(0x17, 0x1d, 0x33)
        } else if model.disabled {
            theme::BG
        } else {
            theme::BG_ELEV
        };
        let mut edit_clicked = false;
        Frame::new()
            .fill(fill)
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(Checkbox::new(checked));
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(&model.id)
                                    .font(theme::body_font())
                                    .strong()
                                    .color(if model.disabled {
                                        theme::TEXT_MUTED
                                    } else {
                                        theme::TEXT
                                    }),
                            );
                            if model.disabled {
                                badge(ui, "oculto", theme::AMBER, theme::AMBER_SOFT);
                            }
                        });
                        // tags
                        let mut tags: Vec<String> = Vec::new();
                        if !model.name.is_empty() && model.name != model.id {
                            tags.push(model.name.clone());
                        }
                        if model.kind != "chat" {
                            tags.push(model.kind.clone());
                        }
                        if !model.model_id.is_empty() && model.model_id != model.id {
                            tags.push(format!("→ {}", model.model_id));
                        }
                        if let Some(context) = model.context {
                            tags.push(format!("ctx {}", studio_core::text::format_tokens(context)));
                        }
                        if let Some(output) = model.output {
                            tags.push(format!("out {}", studio_core::text::format_tokens(output)));
                        }
                        match model.tools {
                            Some(true) => tags.push("ferramentas".into()),
                            Some(false) => tags.push("sem ferramentas".into()),
                            None => {}
                        }
                        if !model.variants.is_empty() {
                            tags.push(format!(
                                "{} variante{}",
                                model.variants.len(),
                                if model.variants.len() == 1 { "" } else { "s" }
                            ));
                        }
                        if !tags.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                for tag in tags {
                                    Frame::new()
                                        .fill(theme::BG_SOFT)
                                        .stroke(Stroke::new(1.0_f32, theme::BORDER))
                                        .corner_radius(CornerRadius::same(4))
                                        .inner_margin(Margin::symmetric(5, 1))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(tag)
                                                    .font(theme::tiny_font())
                                                    .color(theme::TEXT_MUTED),
                                            );
                                        });
                                }
                            });
                        }
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::icon_button(ui, Icon::Trash, "Excluir modelo").clicked() {
                            self.modal = Modal::Confirm(confirm_delete_model(provider, model));
                        }
                        if icons::icon_button(ui, Icon::Pencil, "Editar modelo").clicked() {
                            edit_clicked = true;
                        }
                        let (glyph, hover) = if model.disabled {
                            (Icon::Eye, "Mostrar modelo (voltar ao seletor)")
                        } else {
                            (Icon::EyeOff, "Ocultar modelo (disabled: true)")
                        };
                        if icons::icon_button(ui, glyph, hover).clicked() {
                            self.toggle_model_hidden(&provider.id, &model.id, model.disabled);
                        }
                    });
                });
            });
        edit_clicked
    }

    fn footer_ui(&mut self, ui: &mut Ui) {
        ui.add_space(14.0);
        ui.separator();
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(
                    "Alterações gravadas com backup automático; o OpenCode recarrega em segundo plano.",
                )
                .font(theme::small_font())
                .color(theme::TEXT_FAINT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(
                        "Chaves e contas continuam sendo gerenciadas pelo /connect do OpenCode.",
                    )
                    .font(theme::small_font())
                    .color(theme::TEXT_FAINT),
                );
            });
        });
    }

    // ---------------- modais ----------------

    fn modal_ui(&mut self, ctx: &egui::Context) {
        let modal = std::mem::replace(&mut self.modal, Modal::None);
        match modal {
            Modal::None => {}
            Modal::Provider(form) => self.provider_modal_ui(ctx, form),
            Modal::Model(form) => self.model_modal_ui(ctx, form),
            Modal::DefaultModel { selected, error } => self.default_modal_ui(ctx, selected, error),
            Modal::Backups {
                entries,
                config_dir,
            } => self.backups_modal_ui(ctx, entries, config_dir),
            Modal::Confirm(confirm) => self.confirm_modal_ui(ctx, confirm),
            Modal::RawError { message } => self.raw_error_modal_ui(ctx, message),
        }
    }

    fn provider_modal_ui(&mut self, ctx: &egui::Context, mut form: ProviderForm) {
        let editing = form.editing.is_some();
        let title = if editing {
            format!("Editar provedor \u{201c}{}\u{201d}", form.name)
        } else {
            "Adicionar provedor".to_string()
        };
        let mut submit_now = false;
        let mut close_now = false;
        egui::Modal::new(egui::Id::new("provider-form-modal"))
            .frame(Frame::popup(&ctx.style()).fill(theme::BG_ELEV).inner_margin(Margin::same(18)))
            .show(ctx, |ui| {
                ui.set_width(620.0);
                ui.label(RichText::new(title).font(theme::heading_font()).strong().color(theme::TEXT));
                let subtitle = if editing {
                    format!("Alterando providers.{} no arquivo", form.id)
                } else {
                    "Cria um bloco novo em providers do opencode.jsonc".to_string()
                };
                ui.label(RichText::new(subtitle).font(theme::small_font()).color(theme::TEXT_MUTED));
                ui.add_space(8.0);

                egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        column(ui, 290.0, |ui| {
                            field_label(ui, "ID do provedor *");
                            let id_edit = egui::TextEdit::singleline(&mut form.id)
                                .hint_text("ex.: meugateway")
                                .font(theme::mono_font(12.5))
                                .desired_width(290.0);
                            ui.add_enabled_ui(!editing, |ui| ui.add(id_edit));
                            hint(ui, if editing { "O ID é a chave usada em modelos e políticas e não pode mudar." } else { "Sem espaços, / ou #. Vira o prefixo dos modelos: id/modelo." });
                        });
                        column(ui, 290.0, |ui| {
                            field_label(ui, "Nome de exibição *");
                            ui.add(egui::TextEdit::singleline(&mut form.name).hint_text("ex.: Meu Gateway").desired_width(290.0));
                            hint(ui, "Aparece nos cartões e no seletor de modelos.");
                        });
                    });
                    ui.checkbox(
                        &mut form.catalog,
                        "Usar um provedor do catálogo embutido do OpenCode (sem pacote nem URL próprios)",
                    );
                    hint(ui, "Marque quando o OpenCode já conhece o provedor e você só quer ajustar nome, env ou parâmetros.");
                    ui.add_space(6.0);

                    if !form.catalog {
                        ui.horizontal_top(|ui| {
                            column(ui, 290.0, |ui| {
                                field_label(ui, "Pacote do provedor *");
                                ui.add(egui::TextEdit::singleline(&mut form.package).hint_text("ex.: @opencode/ai/providers/openai-compatible").font(theme::mono_font(12.0)).desired_width(290.0));
                                hint(ui, "openai-compatible = Chat Completions; anthropic-compatible = Messages; openai-compatible/responses = Responses.");
                            });
                            column(ui, 290.0, |ui| {
                                field_label(ui, "URL base (settings.baseURL) *");
                                ui.add(egui::TextEdit::singleline(&mut form.base_url).hint_text("ex.: https://api.exemplo.com/v1").font(theme::mono_font(12.0)).desired_width(290.0));
                                hint(ui, "Normalmente termina em /v1. O pacote acrescenta o caminho da API.");
                            });
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Sugestões:").font(theme::tiny_font()).color(theme::TEXT_FAINT));
                            for pkg in KNOWN_PACKAGES {
                                if ui.link(RichText::new(studio_core::text::short_package(pkg)).font(theme::tiny_font()).color(theme::ACCENT_HOVER)).clicked() {
                                    form.package = pkg.to_string();
                                }
                            }
                        });
                        ui.add_space(4.0);
                    }

                    field_label(ui, "Variáveis de ambiente de credencial (env)");
                    ui.add(egui::TextEdit::singleline(&mut form.env_text).hint_text("ex.: MINHA_CHAVE_API, OUTRA_CHAVE").font(theme::mono_font(12.0)).desired_width(592.0));
                    hint(ui, "Nomes das variáveis, separados por vírgula. O valor da chave fica no /connect do OpenCode ou no ambiente do servidor — não no arquivo.");
                    ui.add_space(4.0);

                    egui::CollapsingHeader::new(RichText::new("Avançado: cabeçalhos HTTP extras e campos extras do corpo").font(theme::small_font()).strong())
                        .default_open(!form.headers.is_empty() || !form.body_text.trim().is_empty())
                        .show(ui, |ui| {
                            field_label(ui, "Cabeçalhos HTTP extras (headers)");
                            let mut remove_index = None;
                            for (index, header) in form.headers.iter_mut().enumerate() {
                                if header.key == "\u{0}" {
                                    remove_index = Some(index);
                                    continue;
                                }
                                ui.horizontal(|ui| {
                                    ui.add(egui::TextEdit::singleline(&mut header.key).hint_text("Cabeçalho, ex.: X-Tenant").font(theme::mono_font(12.0)).desired_width(250.0));
                                    ui.add(egui::TextEdit::singleline(&mut header.value).hint_text("Valor, ex.: {env:MEU_TOKEN}").font(theme::mono_font(12.0)).desired_width(250.0));
                                    if icons::icon_button(ui, Icon::Trash, "Remover cabeçalho").clicked() {
                                        remove_index = Some(index);
                                    }
                                });
                            }
                            if let Some(index) = remove_index {
                                form.headers.remove(index);
                            }
                            if ui.link(RichText::new("+ Adicionar cabeçalho").font(theme::small_font()).color(theme::ACCENT_HOVER)).clicked() {
                                form.headers.push(HeaderEntry { key: String::new(), value: String::new() });
                            }
                            hint(ui, "Opcional. Enviados em toda requisição do provedor; use {env:VARIAVEL} para não escrever segredos no arquivo.");
                            ui.add_space(6.0);
                            field_label(ui, "Campos extras do corpo (body), em JSON");
                            ui.add(egui::TextEdit::multiline(&mut form.body_text).code_editor().hint_text("{ }").desired_rows(3).desired_width(592.0));
                            hint(ui, "Mesclados em todas as requisições deste provedor. Deixe em branco para não usar. Ex.: { \"store\": false }.");
                        });

                    if let Some(error) = &form.error {
                        ui.add_space(6.0);
                        error_box(ui, error);
                    }
                });

                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let submit_label = if editing { "Salvar alterações" } else { "Adicionar provedor" };
                        if ui.add(primary_button(submit_label)).clicked() {
                            form.error = None;
                            submit_now = true;
                        }
                        if ui.add(plain_button("Cancelar")).clicked() {
                            close_now = true;
                        }
                    });
                });
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
                if enter && !form.catalog {
                    // Enter em campo simples envia apenas se o foco não está em textarea
                    // (egui não expõe aqui; deixamos o botão como caminho principal).
                }
            });
        if close_now {
            return;
        }
        if submit_now {
            self.submit_provider_form(form);
        } else {
            self.modal = Modal::Provider(form);
        }
    }

    fn model_modal_ui(&mut self, ctx: &egui::Context, mut form: ModelForm) {
        let editing = form.editing.is_some();
        let title = if editing {
            format!("Editar modelo \u{201c}{}\u{201d}", form.id)
        } else {
            format!("Adicionar modelo a {}", form.provider_name)
        };
        let subtitle = format!(
            "providers.{}.models{}",
            form.provider_id,
            if editing {
                format!(".{}", form.id)
            } else {
                String::new()
            }
        );
        let mut submit_now = false;
        let mut close_now = false;
        egui::Modal::new(egui::Id::new("model-form-modal"))
            .frame(Frame::popup(&ctx.style()).fill(theme::BG_ELEV).inner_margin(Margin::same(18)))
            .show(ctx, |ui| {
                ui.set_width(620.0);
                ui.label(RichText::new(title).font(theme::heading_font()).strong().color(theme::TEXT));
                ui.label(RichText::new(subtitle).font(theme::small_font()).color(theme::TEXT_MUTED));
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        column(ui, 290.0, |ui| {
                            field_label(ui, "ID do modelo (chave em models) *");
                            ui.add_enabled(!editing, egui::TextEdit::singleline(&mut form.id).hint_text("ex.: gpt-6.1-sol").font(theme::mono_font(12.5)).desired_width(290.0));
                            hint(ui, if editing { "O ID não pode ser alterado." } else { "É o que aparece depois de \"provedor/\" na seleção de modelos." });
                        });
                        column(ui, 290.0, |ui| {
                            field_label(ui, "Nome de exibição (opcional)");
                            ui.add(egui::TextEdit::singleline(&mut form.name).hint_text("ex.: GPT-6.1 Sol").desired_width(290.0));
                            hint(ui, "Nome bonito mostrado na interface do OpenCode.");
                        });
                    });
                    ui.horizontal_top(|ui| {
                        column(ui, 290.0, |ui| {
                            field_label(ui, "Tipo");
                            egui::ComboBox::from_id_salt("model-kind")
                                .selected_text(model_type_label(&form.kind))
                                .width(290.0)
                                .show_ui(ui, |ui| {
                                    for kind in MODEL_TYPES {
                                        ui.selectable_value(&mut form.kind, kind.to_string(), model_type_label(kind));
                                    }
                                });
                            hint(ui, "chat aparece para sessões; os demais tipos ficam fora do seletor de sessão.");
                        });
                        column(ui, 290.0, |ui| {
                            field_label(ui, "ID enviado ao provedor (modelID)");
                            ui.add(egui::TextEdit::singleline(&mut form.model_id).hint_text("Opcional: ex.: gpt-6.1-sol-2026-01").font(theme::mono_font(12.0)).desired_width(290.0));
                            hint(ui, "Só preencha se o gateway usar outro identificador internamente.");
                        });
                    });
                    ui.add_space(4.0);
                    ui.horizontal_top(|ui| {
                        column(ui, 180.0, |ui| {
                            field_label(ui, "Contexto (tokens)");
                            ui.add(egui::TextEdit::singleline(&mut form.context).hint_text("ex.: 200000").font(theme::mono_font(12.0)).desired_width(180.0));
                        });
                        column(ui, 180.0, |ui| {
                            field_label(ui, "Saída máxima (tokens)");
                            ui.add(egui::TextEdit::singleline(&mut form.output).hint_text("ex.: 32000").font(theme::mono_font(12.0)).desired_width(180.0));
                        });
                        column(ui, 200.0, |ui| {
                            field_label(ui, "Ferramentas (tools)");
                            egui::ComboBox::from_id_salt("model-tools")
                                .selected_text(match form.tools_choice {
                                    1 => "Sim — habilitar (tools: true)",
                                    2 => "Não — desabilitar (tools: false)",
                                    _ => "Padrão do pacote / catálogo",
                                })
                                .width(200.0)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut form.tools_choice, 0, "Padrão do pacote / catálogo");
                                    ui.selectable_value(&mut form.tools_choice, 1, "Sim — habilitar (tools: true)");
                                    ui.selectable_value(&mut form.tools_choice, 2, "Não — desabilitar (tools: false)");
                                });
                        });
                    });
                    ui.add_space(6.0);
                    field_label(ui, "Variantes (opcional) — id e esforço (reasoningEffort)");
                    let mut remove_index = None;
                    for (index, (variant_id, effort)) in form.variants.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(variant_id).hint_text("ex.: high").font(theme::mono_font(12.0)).desired_width(240.0));
                            ui.add(egui::TextEdit::singleline(effort).hint_text("ex.: high").font(theme::mono_font(12.0)).desired_width(240.0));
                            if icons::icon_button(ui, Icon::Trash, "Remover variante").clicked() {
                                remove_index = Some(index);
                            }
                        });
                    }
                    if let Some(index) = remove_index {
                        form.variants.remove(index);
                    }
                    if ui.link(RichText::new("+ Adicionar variante").font(theme::small_font()).color(theme::ACCENT_HOVER)).clicked() {
                        form.variants.push((String::new(), String::new()));
                    }
                    hint(ui, "Cada variante vira model#variante na seleção; o esforço é gravado em settings.reasoningEffort.");
                    if let Some(error) = &form.error {
                        ui.add_space(6.0);
                        error_box(ui, error);
                    }
                });
                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(primary_button(if editing { "Salvar alterações" } else { "Adicionar modelo" })).clicked() {
                            form.error = None;
                            submit_now = true;
                        }
                        if ui.add(plain_button("Cancelar")).clicked() {
                            close_now = true;
                        }
                    });
                });
            });
        if close_now {
            return;
        }
        if submit_now {
            self.submit_model_form(form);
        } else {
            self.modal = Modal::Model(form);
        }
    }

    fn default_modal_ui(&mut self, ctx: &egui::Context, selected: String, error: Option<String>) {
        let Some(snap) = self.snapshot.clone() else {
            self.modal = Modal::None;
            return;
        };
        let current = snap.summary.default_model.clone();
        let mut options: Vec<(String, String)> =
            vec![("".into(), "— Nenhum (remover o campo model) —".into())];
        for provider in &snap.summary.providers {
            if !provider.enabled {
                continue;
            }
            for model in &provider.models {
                if model.disabled || model.kind != "chat" {
                    continue;
                }
                let label = format!(
                    "{} — {}{} ({}/{})",
                    provider.name,
                    if model.name.is_empty() || model.name == model.id {
                        &model.id
                    } else {
                        &model.name
                    },
                    if model.name.is_empty() || model.name == model.id {
                        String::new()
                    } else {
                        format!(" ({})", model.id)
                    },
                    provider.id,
                    model.id
                );
                options.push((format!("{}/{}", provider.id, model.id), label));
            }
        }
        let mut chosen = selected;
        let mut submit_now = false;
        let mut close_now = false;
        egui::Modal::new(egui::Id::new("default-model-modal"))
            .frame(Frame::popup(&ctx.style()).fill(theme::BG_ELEV).inner_margin(Margin::same(18)))
            .show(ctx, |ui| {
                ui.set_width(540.0);
                ui.label(RichText::new("Escolher modelo padrão").font(theme::heading_font()).strong());
                ui.label(RichText::new("Define o campo \"model\" do opencode.jsonc (provedor/modelo)").font(theme::small_font()).color(theme::TEXT_MUTED));
                ui.add_space(8.0);
                if options.len() == 1 {
                    ui.label(RichText::new("Nenhum modelo de chat visível em provedor ativo. Ative um provedor e desoculte ao menos um modelo primeiro.").font(theme::small_font()).color(theme::TEXT_FAINT));
                } else {
                    let selected_label = options
                        .iter()
                        .find(|(value, _)| *value == chosen)
                        .map(|(_, label)| label.clone())
                        .unwrap_or_else(|| "— Selecione —".into());
                    egui::ComboBox::from_id_salt("default-model-select")
                        .selected_text(selected_label)
                        .width(500.0)
                        .show_ui(ui, |ui| {
                            for (value, label) in &options {
                                ui.selectable_value(&mut chosen, value.clone(), label);
                            }
                        });
                    if !options.iter().any(|(v, _)| *v == current) && !current.is_empty() {
                        ui.label(RichText::new(format!("O padrão atual ({current}) não está na lista de provedores ativos com modelo visível; ele será limpo ou substituído ao salvar.")).font(theme::tiny_font()).color(theme::AMBER));
                    } else {
                        ui.label(RichText::new("O campo model do opencode.jsonc passa a apontar para esta escolha nas próximas sessões. Sessões já abertas não mudam.").font(theme::tiny_font()).color(theme::TEXT_FAINT));
                    }
                }
                if let Some(error) = &error {
                    error_box(ui, error);
                }
                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(options.len() > 1, primary_button("Definir padrão")).clicked() {
                            submit_now = true;
                        }
                        if ui.add(plain_button("Cancelar")).clicked() {
                            close_now = true;
                        }
                    });
                });
            });
        if close_now {
            return;
        }
        if submit_now {
            self.submit_default_model(chosen);
        } else {
            self.modal = Modal::DefaultModel {
                selected: chosen,
                error,
            };
        }
    }

    fn backups_modal_ui(
        &mut self,
        ctx: &egui::Context,
        entries: Vec<BackupEntry>,
        config_dir: String,
    ) {
        let mut restore: Option<String> = None;
        let mut close_now = false;
        egui::Modal::new(egui::Id::new("backups-modal"))
            .frame(Frame::popup(&ctx.style()).fill(theme::BG_ELEV).inner_margin(Margin::same(18)))
            .show(ctx, |ui| {
                ui.set_width(640.0);
                ui.label(RichText::new("Backups do opencode.jsonc").font(theme::heading_font()).strong());
                ui.label(RichText::new(format!("Cópias criadas automaticamente antes de cada gravação desta página, em {config_dir}")).font(theme::small_font()).color(theme::TEXT_MUTED));
                ui.add_space(8.0);
                if entries.is_empty() {
                    ui.label(RichText::new("Nenhum backup encontrado. Quando você salvar alguma alteração, uma cópia do arquivo atual aparece aqui.").font(theme::small_font()).color(theme::TEXT_FAINT));
                } else {
                    egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                        for backup in entries.iter().take(100) {
                            Frame::new()
                                .fill(theme::BG)
                                .stroke(Stroke::new(1.0_f32, theme::BORDER))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(&backup.name).font(theme::mono_font(11.5)).color(theme::TEXT));
                                            ui.label(RichText::new(format!("{} · {}", studio_core::text::format_timestamp(backup.modified_unix), studio_core::text::format_bytes(backup.size))).font(theme::tiny_font()).color(theme::TEXT_FAINT));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if ui.add(egui::Button::new(RichText::new("Restaurar").font(theme::tiny_font())).fill(theme::BG_SOFT)).clicked() {
                                                restore = Some(backup.name.clone());
                                            }
                                        });
                                    });
                                });
                            ui.add_space(4.0);
                        }
                        if entries.len() > 100 {
                            ui.label(RichText::new(format!("Mostrando os 100 mais recentes de {} backups.", entries.len())).font(theme::tiny_font()).color(theme::TEXT_FAINT));
                        }
                    });
                }
                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(plain_button("Fechar")).clicked() {
                            close_now = true;
                        }
                    });
                });
            });
        if let Some(name) = restore {
            let modified = entries
                .iter()
                .find(|b| b.name == name)
                .map(|b| b.modified_unix)
                .unwrap_or(0);
            self.modal = Modal::Confirm(ConfirmState {
                title: "Restaurar este backup?".into(),
                lines: vec![
                    "O conteúdo atual do opencode.jsonc será substituído pelo backup selecionado.".into(),
                    format!("{name} — {}", studio_core::text::format_timestamp(modified)),
                ],
                bullets: vec![
                    "O arquivo atual é salvo em um novo backup antes de restaurar, então dá para voltar atrás.".into(),
                    "Depois de restaurar, o OpenCode é recarregado.".into(),
                ],
                confirm_label: "Restaurar backup".into(),
                danger: false,
                action: ConfirmAction::RestoreBackup(name),
                error: None,
            });
            return;
        }
        if close_now {
            return;
        }
        self.modal = Modal::Backups {
            entries,
            config_dir,
        };
    }

    fn confirm_modal_ui(&mut self, ctx: &egui::Context, mut confirm: ConfirmState) {
        let mut submit_now = false;
        let mut close_now = false;
        egui::Modal::new(egui::Id::new("confirm-modal"))
            .frame(
                Frame::popup(&ctx.style())
                    .fill(theme::BG_ELEV)
                    .inner_margin(Margin::same(18)),
            )
            .show(ctx, |ui| {
                ui.set_width(500.0);
                ui.label(
                    RichText::new(&confirm.title)
                        .font(theme::heading_font())
                        .strong()
                        .color(theme::TEXT),
                );
                ui.add_space(6.0);
                for line in &confirm.lines {
                    ui.add(
                        egui::Label::new(
                            RichText::new(line)
                                .font(theme::body_font())
                                .color(theme::TEXT),
                        )
                        .wrap(),
                    );
                }
                if !confirm.bullets.is_empty() {
                    ui.add_space(4.0);
                    for bullet in &confirm.bullets {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("•")
                                    .font(theme::small_font())
                                    .color(theme::TEXT_FAINT),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(bullet)
                                        .font(theme::small_font())
                                        .color(theme::TEXT_MUTED),
                                )
                                .wrap(),
                            );
                        });
                    }
                }
                if let Some(error) = &confirm.error {
                    error_box(ui, error);
                }
                ui.add_space(10.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = confirm.confirm_label.clone();
                        let button = if confirm.danger {
                            egui::Button::new(
                                RichText::new(label)
                                    .strong()
                                    .color(Color32::from_rgb(0xfc, 0xa5, 0xa5)),
                            )
                            .fill(theme::RED_SOFT)
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xb0, 0x4a, 0x4a)))
                        } else {
                            egui::Button::new(RichText::new(label).strong().color(Color32::WHITE))
                                .fill(theme::ACCENT)
                                .stroke(Stroke::new(1.0_f32, theme::ACCENT))
                        };
                        if ui.add(button).clicked() {
                            confirm.error = None;
                            submit_now = true;
                        }
                        if ui.add(plain_button("Cancelar")).clicked() {
                            close_now = true;
                        }
                    });
                });
            });
        if close_now {
            return;
        }
        if submit_now {
            self.submit_confirm(confirm);
        } else {
            self.modal = Modal::Confirm(confirm);
        }
    }

    fn raw_error_modal_ui(&mut self, ctx: &egui::Context, message: String) {
        let mut close_now = false;
        egui::Modal::new(egui::Id::new("raw-error-modal"))
            .frame(
                Frame::popup(&ctx.style())
                    .fill(theme::BG_ELEV)
                    .inner_margin(Margin::same(18)),
            )
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(
                    RichText::new("Não foi possível concluir")
                        .font(theme::heading_font())
                        .strong(),
                );
                error_box(ui, &message);
                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(plain_button("Fechar")).clicked() {
                            close_now = true;
                        }
                    });
                });
            });
        if close_now {
            return;
        }
        self.modal = Modal::RawError { message };
    }

    // ---------------- toasts ----------------

    fn toasts_ui(&mut self, ctx: &egui::Context) {
        let mut dismissed: Option<usize> = None;
        egui::Area::new(egui::Id::new("toasts-area"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -16.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_max_width(420.0);
                for (index, toast) in self.toasts.iter().enumerate() {
                    let (accent, icon) = match toast.kind {
                        ToastKind::Success => (theme::GREEN, Icon::Check),
                        ToastKind::Error => (theme::RED, Icon::Alert),
                        ToastKind::Info => (theme::ACCENT_HOVER, Icon::Info),
                    };
                    Frame::new()
                        .fill(theme::BG_SOFT)
                        .stroke(Stroke::new(1.0_f32, accent))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                icons::icon(ui, icon, accent, 18.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(&toast.title)
                                            .font(theme::small_font())
                                            .strong()
                                            .color(theme::TEXT),
                                    );
                                    if !toast.message.is_empty() {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&toast.message)
                                                    .font(theme::tiny_font())
                                                    .color(theme::TEXT_MUTED),
                                            )
                                            .wrap(),
                                        );
                                    }
                                });
                                if icons::icon_button(ui, Icon::Close, "Fechar").clicked() {
                                    dismissed = Some(index);
                                }
                            });
                        });
                    ui.add_space(4.0);
                }
            });
        if let Some(index) = dismissed {
            self.toasts.remove(index);
        }
    }
}

// ---------------------------------------------------------------------------
// Form builders
// ---------------------------------------------------------------------------

impl ProviderForm {
    fn new(editing: Option<String>) -> Self {
        Self {
            editing,
            id: String::new(),
            name: String::new(),
            catalog: false,
            package: String::new(),
            base_url: String::new(),
            env_text: String::new(),
            headers: Vec::new(),
            body_text: String::new(),
            error: None,
        }
    }

    fn edit(provider: &studio_core::domain::ProviderSummary) -> Self {
        let headers: Vec<HeaderEntry> = provider
            .headers
            .iter()
            .map(|(key, value)| HeaderEntry {
                key: key.clone(),
                value: value.clone(),
            })
            .collect();
        let body_text = if provider.body.is_empty() {
            String::new()
        } else {
            serde_json::to_string_pretty(&serde_json::Value::Object(provider.body.clone()))
                .unwrap_or_default()
        };
        Self {
            editing: Some(provider.id.clone()),
            id: provider.id.clone(),
            name: provider.name.clone(),
            catalog: provider.catalog,
            package: provider.package.clone(),
            base_url: provider.base_url.clone(),
            env_text: provider.env.join(", "),
            headers,
            body_text,
            error: None,
        }
    }
}

impl ModelForm {
    fn new(
        provider: &studio_core::domain::ProviderSummary,
        model: Option<&studio_core::domain::ModelSummary>,
    ) -> Self {
        match model {
            Some(model) => Self {
                provider_id: provider.id.clone(),
                provider_name: provider.name.clone(),
                editing: Some(model.id.clone()),
                id: model.id.clone(),
                name: model.name.clone(),
                kind: model.kind.clone(),
                model_id: model.model_id.clone(),
                context: model.context.map(|v| v.to_string()).unwrap_or_default(),
                output: model.output.map(|v| v.to_string()).unwrap_or_default(),
                tools_choice: match model.tools {
                    Some(true) => 1,
                    Some(false) => 2,
                    None => 0,
                },
                variants: model
                    .variants
                    .iter()
                    .map(|v| (v.id.clone(), v.effort.clone()))
                    .collect(),
                error: None,
            },
            None => Self {
                provider_id: provider.id.clone(),
                provider_name: provider.name.clone(),
                editing: None,
                id: String::new(),
                name: String::new(),
                kind: "chat".into(),
                model_id: String::new(),
                context: String::new(),
                output: String::new(),
                tools_choice: 0,
                variants: vec![(String::new(), String::new())],
                error: None,
            },
        }
    }
}

fn confirm_delete_provider(provider: &studio_core::domain::ProviderSummary) -> ConfirmState {
    let mut lines = vec![format!(
        "O bloco providers.{} será removido do opencode.jsonc.",
        provider.id
    )];
    if !provider.models.is_empty() {
        let hidden = provider.models.iter().filter(|m| m.disabled).count();
        let mut text = format!(
            "Isso também remove a configuração de {} modelo{}",
            provider.models.len(),
            if provider.models.len() == 1 { "" } else { "s" }
        );
        if hidden > 0 {
            text.push_str(&format!(
                " ({hidden} oculto{})",
                if hidden == 1 { "" } else { "s" }
            ));
        }
        text.push_str(" declarado");
        text.push_str(if provider.models.len() == 1 { "" } else { "s" });
        text.push_str(" nele.");
        lines.push(text);
    }
    let mut bullets = Vec::new();
    if !provider.enabled && provider.denied_by == Some("provider") {
        bullets
            .push("A regra de política própria que o desativa também será removida.".to_string());
    }
    if !provider.enabled && provider.denied_by == Some("policy") {
        bullets.push(format!(
            "A política ampla que o bloqueia (resource {}) continuará valendo para outros provedores.",
            provider.policy_resource.clone().unwrap_or_else(|| "*".into())
        ));
    }
    bullets
        .push("As conexões salvas no /connect e as variáveis de ambiente não são apagadas.".into());
    ConfirmState {
        title: format!("Excluir o provedor \u{201c}{}\u{201d}?", provider.name),
        lines,
        bullets,
        confirm_label: "Excluir provedor".into(),
        danger: true,
        action: ConfirmAction::DeleteProvider(provider.id.clone()),
        error: None,
    }
}

fn confirm_delete_model(
    provider: &studio_core::domain::ProviderSummary,
    model: &studio_core::domain::ModelSummary,
) -> ConfirmState {
    let mut lines = vec![format!(
        "O modelo será removido de providers.{}.models.",
        provider.id
    )];
    let mut bullets =
        vec!["A alteração cria backup do arquivo e recarrega o OpenCode.".to_string()];
    if !model.disabled {
        bullets.insert(0, "Se só quer escondê-lo da seleção sem perder os dados, use “Ocultar” em vez de excluir.".into());
    }
    let _ = &mut lines;
    ConfirmState {
        title: format!("Excluir o modelo \u{201c}{}\u{201d}?", model.id),
        lines,
        bullets,
        confirm_label: "Excluir modelo".into(),
        danger: true,
        action: ConfirmAction::DeleteModel(provider.id.clone(), model.id.clone()),
        error: None,
    }
}

fn confirm_delete_models(
    provider: &studio_core::domain::ProviderSummary,
    ids: &[String],
) -> ConfirmState {
    let total = ids.len();
    let hidden = ids
        .iter()
        .filter(|id| provider.models.iter().any(|m| &m.id == *id && m.disabled))
        .count();
    let mut bullets = vec![
        "A exclusão em lote cria um único backup e uma única recarga do OpenCode.".to_string(),
    ];
    if hidden < total {
        bullets.insert(
            0,
            "Se só quer esconder da seleção sem perder os dados, use “Ocultar” em vez de excluir."
                .to_string(),
        );
    }
    let max_shown = 12;
    let lines = vec![
        format!(
            "Os seguintes {} modelos serão removidos de providers.{}.models:",
            total, provider.id
        ),
        ids.iter()
            .take(max_shown)
            .map(|id| format!("• {id}"))
            .collect::<Vec<_>>()
            .join("\n"),
    ];
    let mut lines = lines;
    if total > max_shown {
        lines.push(format!("… e mais {} modelo(s).", total - max_shown));
    }
    ConfirmState {
        title: format!(
            "Excluir {} modelo{} de \u{201c}{}\u{201d}?",
            total,
            if total == 1 { "" } else { "s" },
            provider.name
        ),
        lines,
        bullets,
        confirm_label: format!("Excluir {}", if total == 1 { "modelo" } else { "modelos" }),
        danger: true,
        action: ConfirmAction::DeleteModels(provider.id.clone(), ids.to_vec()),
        error: None,
    }
}

// ---------------------------------------------------------------------------
// Small widgets
// ---------------------------------------------------------------------------

fn badge(ui: &mut Ui, text: &str, color: Color32, fill: Color32) {
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.5)))
        .corner_radius(CornerRadius::same(99))
        .inner_margin(Margin::symmetric(7, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .font(theme::tiny_font())
                    .strong()
                    .color(color),
            );
        });
}

/// Coluna de largura fixa para formulários (evita que textos de ajuda longos
/// espremam a coluna vizinha).
fn column<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 0.0),
        egui::Layout::top_down(egui::Align::LEFT),
        |ui| {
            ui.set_width(width);
            add(ui)
        },
    )
    .inner
}

/// Texto de ajuda pequeno, com quebra de linha dentro da coluna.
fn hint(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(theme::tiny_font())
                .color(theme::TEXT_FAINT),
        )
        .wrap(),
    )
}

fn field_label(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme::small_font())
            .strong()
            .color(theme::TEXT_MUTED),
    );
}

fn error_box(ui: &mut Ui, text: &str) {
    Frame::new()
        .fill(theme::RED_SOFT)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x7f, 0x35, 0x3a)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(text)
                        .font(theme::small_font())
                        .color(Color32::from_rgb(0xfe, 0xca, 0xca)),
                )
                .wrap(),
            );
        });
}

fn primary_button(text: &str) -> egui::Button<'static> {
    let owned: &'static str = Box::leak(text.to_string().into_boxed_str());
    egui::Button::new(RichText::new(owned).strong().color(Color32::WHITE))
        .fill(theme::ACCENT)
        .stroke(Stroke::new(1.0_f32, theme::ACCENT))
}

fn plain_button(text: &str) -> egui::Button<'static> {
    let owned: &'static str = Box::leak(text.to_string().into_boxed_str());
    egui::Button::new(RichText::new(owned)).fill(theme::BG_SOFT)
}

fn toggle_set(set: &mut std::collections::HashSet<String>, id: &str) {
    if !set.remove(id) {
        set.insert(id.to_string());
    }
}

fn account_summary(snap: &Snapshot, provider_id: &str) -> String {
    match snap.accounts.iter().find(|a| a.provider_id == provider_id) {
        Some(entry) if !entry.accounts.is_empty() => entry
            .accounts
            .iter()
            .map(account_label)
            .collect::<Vec<_>>()
            .join(", "),
        _ => "—".into(),
    }
}

fn account_label(account: &AccountInfo) -> String {
    if account.is_credential {
        if account.label.is_empty() {
            account.method.clone()
        } else {
            account.label.clone()
        }
    } else {
        format!("env: {}", account.variable)
    }
}

fn shorten_middle(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_string();
    }
    let head = max / 2 - 1;
    let tail = max - head - 1;
    let first: String = chars[..head].iter().collect();
    let last: String = chars[chars.len() - tail..].iter().collect();
    format!("{first}…{last}")
}

/// Caixa de seleção desenhada (funciona em qualquer fonte, com estado parcial).
struct Checkbox<'a> {
    checked: &'a mut bool,
    partial: bool,
}

impl<'a> Checkbox<'a> {
    fn new(checked: &'a mut bool) -> Self {
        Self {
            checked,
            partial: false,
        }
    }
    fn partial(mut self, partial: bool) -> Self {
        self.partial = partial;
        self
    }
}

impl egui::Widget for Checkbox<'_> {
    fn ui(self, ui: &mut Ui) -> egui::Response {
        let size = 18.0;
        let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
        let rect = rect.shrink(1.0);
        let visuals = ui.style().interact(&response);
        let fill = if *self.checked || self.partial {
            theme::ACCENT
        } else if response.hovered() {
            theme::BG_HOVER
        } else {
            theme::BG_SOFT
        };
        let stroke = if *self.checked || self.partial {
            Stroke::new(1.0_f32, theme::ACCENT_HOVER)
        } else if response.hovered() {
            Stroke::new(1.0_f32, theme::TEXT_MUTED)
        } else {
            Stroke::new(1.0_f32, theme::BORDER_STRONG)
        };
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(4),
            fill,
            stroke,
            egui::StrokeKind::Inside,
        );
        let c = rect.center();
        if *self.checked {
            let stroke = Stroke::new(2.0_f32, Color32::WHITE);
            let pts = vec![
                egui::pos2(c.x - 4.6, c.y + 0.2),
                egui::pos2(c.x - 1.4, c.y + 3.4),
                egui::pos2(c.x + 4.8, c.y - 3.4),
            ];
            ui.painter().add(egui::Shape::line(pts, stroke));
        } else if self.partial {
            let stroke = Stroke::new(2.0_f32, Color32::WHITE);
            ui.painter().line_segment(
                [egui::pos2(c.x - 4.5, c.y), egui::pos2(c.x + 4.5, c.y)],
                stroke,
            );
        }
        let _ = visuals;
        if response.clicked() {
            *self.checked = !*self.checked;
        }
        response
    }
}

/// Interruptor desenhado (pílula) que devolve se foi clicado.
struct Switch {
    on: bool,
}

impl Switch {
    fn new(on: bool) -> Self {
        Self { on }
    }
}

impl egui::Widget for Switch {
    fn ui(self, ui: &mut Ui) -> egui::Response {
        let desired = egui::vec2(38.0, 22.0);
        let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::click());
        let visuals = ui.style().interact(&response);
        let track = if self.on {
            theme::ACCENT
        } else {
            theme::BG_SOFT
        };
        let stroke = if response.hovered() {
            Stroke::new(1.0_f32, theme::ACCENT_HOVER)
        } else {
            Stroke::new(1.0_f32, theme::BORDER_STRONG)
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(11),
            track,
            stroke,
            egui::StrokeKind::Inside,
        );
        let radius = 8.0;
        let cx = if self.on {
            rect.right() - radius - 3.5
        } else {
            rect.left() + radius + 3.5
        };
        let knob = if self.on {
            Color32::WHITE
        } else {
            theme::TEXT_MUTED
        };
        ui.painter()
            .circle_filled(egui::pos2(cx, rect.center().y), radius, knob);
        let _ = visuals;
        response
    }
}
