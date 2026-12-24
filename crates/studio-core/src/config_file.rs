//! Leitura/gravação do `opencode.jsonc` com edições cirúrgicas via CST
//! (comentários, indentação e quebras de linha do restante do arquivo são preservados),
//! backup automático e escrita atômica.

use crate::domain::is_object;
use crate::error::{ErrorCode, StudioError};
use crate::text::backup_stamp;
use jsonc_parser::ParseOptions;
use jsonc_parser::cst::{CstInputValue, CstObject, CstRootNode};
use jsonc_parser::json;
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const PROVIDER_BACKUP_MARKER: &str = ".before-provider-studio-";

/// Caminho padrão: `~/.config/opencode/opencode.jsonc` (ou `opencode.json` se só ele existir).
pub fn default_config_path() -> PathBuf {
    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| home.join(".config"));
    let dir = base.join("opencode");
    let jsonc = dir.join("opencode.jsonc");
    let json = dir.join("opencode.json");
    if jsonc.exists() {
        return jsonc;
    }
    if json.exists() {
        return json;
    }
    jsonc
}

pub fn resolve_config_path(explicit: Option<&str>) -> PathBuf {
    match explicit {
        Some(value) if !value.trim().is_empty() => {
            let expanded = expand_tilde(value.trim());
            if expanded.is_absolute() {
                expanded
            } else {
                env::current_dir()
                    .unwrap_or_else(|_| PathBuf::from("."))
                    .join(expanded)
            }
        }
        _ => default_config_path(),
    }
}

/// Expande `~/...` e `~\...` para o diretório do usuário.
pub fn expand_tilde(value: &str) -> PathBuf {
    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default();
    if value == "~" {
        return home;
    }
    if let Some(rest) = value
        .strip_prefix("~/")
        .or_else(|| value.strip_prefix("~\\"))
    {
        return home.join(rest);
    }
    PathBuf::from(value)
}

pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub struct LoadedConfig {
    pub path: PathBuf,
    pub exists: bool,
    pub text: String,
    pub doc: serde_json::Value,
}

/// Faz o parse do JSONC (aceita comentários, vírgulas finais e o JSON5 frouxo do parser),
/// com mensagem em português e linha/coluna do primeiro erro.
pub fn parse_config(text: &str, path: &Path) -> Result<serde_json::Value, StudioError> {
    if text.trim().is_empty() {
        return Ok(serde_json::Value::Object(serde_json::Map::new()));
    }
    let parsed =
        jsonc_parser::parse_to_serde_value(text, &ParseOptions::default()).map_err(|error| {
            let line = error.line_display();
            let column = error.column_display();
            let mut err = StudioError::new(
                ErrorCode::ParseError,
                format!(
                    "JSON inválido em {} (linha {line}, coluna {column}: {}). Nada foi alterado.",
                    path.display(),
                    error.kind()
                ),
            );
            err.line = Some(line);
            err.column = Some(column);
            err
        })?;
    if !is_object(&parsed) {
        return Err(StudioError::new(
            ErrorCode::ParseError,
            format!(
                "O arquivo {} não contém um objeto JSON no topo. Nada foi alterado.",
                path.display()
            ),
        ));
    }
    Ok(parsed)
}

pub fn read_config(path: &Path) -> Result<LoadedConfig, StudioError> {
    match fs::read_to_string(path) {
        Ok(text) => {
            let doc = parse_config(&text, path)?;
            Ok(LoadedConfig {
                path: path.to_path_buf(),
                exists: true,
                text,
                doc,
            })
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(LoadedConfig {
            path: path.to_path_buf(),
            exists: false,
            text: String::new(),
            doc: serde_json::Value::Object(serde_json::Map::new()),
        }),
        Err(error) => Err(StudioError::new(
            ErrorCode::ReadError,
            format!("Não foi possível ler {}: {error}", path.display()),
        )),
    }
}

/// Garante que `providers.<id>` existe no documento.
pub fn require_provider<'a>(
    doc: &'a serde_json::Value,
    id: &str,
) -> Result<&'a serde_json::Value, StudioError> {
    let provider = doc
        .get("providers")
        .and_then(|p| p.get(id))
        .filter(|p| p.is_object());
    match provider {
        Some(p) => Ok(p),
        None => Err(StudioError::new(
            ErrorCode::ProviderNotFound,
            format!("Provedor \"{id}\" não encontrado em providers."),
        )),
    }
}

pub fn require_model(
    doc: &serde_json::Value,
    provider_id: &str,
    model_id: &str,
) -> Result<(), StudioError> {
    let provider = require_provider(doc, provider_id)?;
    let exists = provider
        .get("models")
        .and_then(|m| m.as_object())
        .map(|m| m.contains_key(model_id))
        .unwrap_or(false);
    if !exists {
        return Err(StudioError::new(
            ErrorCode::ModelNotFound,
            format!("Modelo \"{model_id}\" não encontrado no provedor \"{provider_id}\"."),
        ));
    }
    Ok(())
}

fn parse_cst(text: &str, path: &Path) -> Result<CstRootNode, StudioError> {
    if text.trim().is_empty() {
        return CstRootNode::parse("{}", &ParseOptions::default())
            .map_err(|e| StudioError::new(ErrorCode::ParseError, e.to_string()));
    }
    CstRootNode::parse(text, &ParseOptions::default()).map_err(|error| {
        StudioError::new(
            ErrorCode::ParseError,
            format!(
                "JSON inválido em {}: {}. Nada foi alterado.",
                path.display(),
                error.kind()
            ),
        )
    })
}

fn serde_to_input(value: &serde_json::Value) -> CstInputValue {
    match value {
        serde_json::Value::Null => json!(null),
        serde_json::Value::Bool(b) => CstInputValue::Bool(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                if i >= 0 && i <= u64::MAX as i64 {
                    CstInputValue::Number(i.to_string())
                } else {
                    CstInputValue::Number(n.to_string())
                }
            } else if let Some(u) = n.as_u64() {
                CstInputValue::Number(u.to_string())
            } else {
                CstInputValue::Number(n.to_string())
            }
        }
        serde_json::Value::String(s) => CstInputValue::String(s.clone()),
        serde_json::Value::Array(items) => {
            CstInputValue::Array(items.iter().map(serde_to_input).collect())
        }
        serde_json::Value::Object(map) => CstInputValue::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), serde_to_input(v)))
                .collect(),
        ),
    }
}

fn apply_cst(
    text: &str,
    path: &Path,
    edit: impl FnOnce(&CstRootNode),
) -> Result<String, StudioError> {
    let normal = if text.trim().is_empty() { "{}" } else { text };
    let root = parse_cst(normal, path)?;
    edit(&root);
    let mut out = root.to_string();
    if text.trim().is_empty() {
        // Arquivo novo: garante quebra de linha no final.
        if !out.ends_with('\n') {
            out.push('\n');
        }
    }
    // Sanidade: o resultado precisa continuar sendo JSONC válido e objeto no topo.
    let _ = parse_config(&out, path)?;
    Ok(out)
}

fn providers_object(root: &CstRootNode) -> Option<CstObject> {
    root.object_value()?.object_value("providers")
}

/// Oculta (grava `"disabled": true`) ou mostra (remove `disabled`) um modelo.
pub fn set_model_disabled_text(
    text: &str,
    provider_id: &str,
    model_id: &str,
    disabled: bool,
    path: &Path,
) -> Result<String, StudioError> {
    let doc = parse_config(text, path)?;
    require_model(&doc, provider_id, model_id)?;
    set_models_disabled_text(text, provider_id, &[model_id.to_string()], disabled, path)
}

/// Oculta ou mostra vários modelos de um provedor numa única edição do arquivo
/// (um parse, uma gravação). Só mexe nos modelos cujo estado realmente muda.
pub fn set_models_disabled_text(
    text: &str,
    provider_id: &str,
    model_ids: &[String],
    disabled: bool,
    path: &Path,
) -> Result<String, StudioError> {
    let doc = parse_config(text, path)?;
    let provider = require_provider(&doc, provider_id)?;
    let models = provider.get("models").and_then(|m| m.as_object());
    let mut targets: Vec<String> = Vec::new();
    for id in model_ids {
        let Some(entry) = models.and_then(|m| m.get(id.as_str())) else {
            continue;
        };
        let currently_disabled = entry.get("disabled").and_then(|v| v.as_bool()) == Some(true);
        if currently_disabled != disabled {
            targets.push(id.clone());
        }
    }
    if targets.is_empty() {
        return Ok(text.to_string());
    }
    apply_cst(text, path, |root| {
        if let Some(providers) = providers_object(root)
            && let Some(provider) = providers.object_value(provider_id)
            && let Some(models) = provider.object_value("models")
        {
            for model_id in &targets {
                let Some(entry) = models.get(model_id) else {
                    continue;
                };
                let mut updated = entry
                    .object_value()
                    .and_then(|o| o.to_serde_value())
                    .and_then(|v| v.as_object().cloned())
                    .unwrap_or_default();
                if disabled {
                    updated.insert("disabled".into(), serde_json::Value::Bool(true));
                    entry.set_value(serde_to_input(&serde_json::Value::Object(updated)));
                } else {
                    updated.remove("disabled");
                    if updated.is_empty() {
                        entry.set_value(json!({}));
                    } else {
                        entry.set_value(serde_to_input(&serde_json::Value::Object(updated)));
                    }
                }
            }
        }
    })
}

pub fn add_provider_text(
    text: &str,
    id: &str,
    entry: &serde_json::Value,
    path: &Path,
) -> Result<String, StudioError> {
    let doc = parse_config(text, path)?;
    if doc
        .get("providers")
        .and_then(|p| p.get(id))
        .and_then(|p| p.as_object())
        .is_some()
    {
        return Err(StudioError::new(
            ErrorCode::ProviderExists,
            format!("Já existe um provedor com o ID \"{id}\"."),
        ));
    }
    apply_cst(text, path, |root| {
        let obj = root.object_value_or_set();
        let providers = obj.object_value_or_set("providers");
        providers.append(id, serde_to_input(entry));
    })
}

pub fn update_provider_text(
    text: &str,
    id: &str,
    entry: &serde_json::Value,
    path: &Path,
) -> Result<String, StudioError> {
    let doc = parse_config(text, path)?;
    require_provider(&doc, id)?;
    apply_cst(text, path, |root| {
        if let Some(providers) = providers_object(root)
            && let Some(provider) = providers.get(id)
        {
            provider.set_value(serde_to_input(entry));
        }
    })
}

fn remove_exact_provider_policies(root: &CstRootNode, id: &str) {
    let Some(obj) = root.object_value() else {
        return;
    };
    let Some(policies) = obj.array_value("policies") else {
        return;
    };
    let elements = policies.elements();
    for element in elements.into_iter().rev() {
        let Some(value) = element.to_serde_value() else {
            continue;
        };
        let matches = value.get("action").and_then(|a| a.as_str()) == Some("provider.use")
            && value.get("resource").and_then(|r| r.as_str()) == Some(id);
        if matches {
            element.remove();
        }
    }
}

pub fn remove_provider_text(text: &str, id: &str, path: &Path) -> Result<String, StudioError> {
    let doc = parse_config(text, path)?;
    require_provider(&doc, id)?;
    let next = apply_cst(text, path, |root| {
        remove_exact_provider_policies(root, id);
        if let Some(providers) = providers_object(root)
            && let Some(provider) = providers.get(id)
        {
            provider.remove();
        }
    })?;
    let after = parse_config(&next, path)?;
    let providers_empty = after
        .get("providers")
        .and_then(|p| p.as_object())
        .map(|p| p.is_empty())
        .unwrap_or(false);
    let mut next = next;
    if providers_empty {
        next = apply_cst(&next, path, |root| {
            if let Some(obj) = root.object_value()
                && let Some(providers) = obj.get("providers")
            {
                providers.remove();
            }
        })?;
    }
    let final_doc = parse_config(&next, path)?;
    let policies_empty = final_doc
        .get("policies")
        .and_then(|p| p.as_array())
        .map(|p| p.is_empty())
        .unwrap_or(false);
    if policies_empty {
        next = apply_cst(&next, path, |root| {
            if let Some(obj) = root.object_value()
                && let Some(policies) = obj.get("policies")
            {
                policies.remove();
            }
        })?;
    }
    Ok(next)
}

/// Resultado de ativar/desativar um provedor.
pub struct ToggleOutcome {
    pub text: String,
    /// Verdadeiro quando foi preciso adicionar uma exceção `allow` explícita.
    pub allow_exception: bool,
}

pub fn set_provider_enabled_text(
    text: &str,
    id: &str,
    enabled: bool,
    path: &Path,
) -> Result<ToggleOutcome, StudioError> {
    let doc = parse_config(text, path)?;
    require_provider(&doc, id)?;

    // 1) remove regras explícitas do provedor, sempre do último para o primeiro
    let mut next = apply_cst(text, path, |root| remove_exact_provider_policies(root, id))?;

    let parsed = parse_config(&next, path)?;
    let policies_value = parsed
        .get("policies")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let is_array = policies_value.is_array();
    let count = policies_value.as_array().map(|a| a.len()).unwrap_or(0);
    let mut allow_exception = false;

    if !enabled {
        let rule = serde_json::json!({
            "action": "provider.use",
            "resource": id,
            "effect": "deny"
        });
        next = apply_cst(&next, path, |root| {
            let obj = root.object_value_or_set();
            let policies = obj.array_value_or_set("policies");
            policies.append(serde_to_input(&rule));
        })?;
    } else {
        let denied = crate::domain::provider_access(&policies_value, id).denied;
        if denied {
            allow_exception = true;
            let rule = serde_json::json!({
                "action": "provider.use",
                "resource": id,
                "effect": "allow"
            });
            next = apply_cst(&next, path, |root| {
                let obj = root.object_value_or_set();
                let policies = obj.array_value_or_set("policies");
                policies.append(serde_to_input(&rule));
            })?;
        }
        let _ = (is_array, count);
    }

    Ok(ToggleOutcome {
        text: next,
        allow_exception,
    })
}

pub fn add_model_text(
    text: &str,
    provider_id: &str,
    model_id: &str,
    entry: &serde_json::Value,
    path: &Path,
) -> Result<String, StudioError> {
    let doc = parse_config(text, path)?;
    let provider = require_provider(&doc, provider_id)?;
    let exists = provider
        .get("models")
        .and_then(|m| m.as_object())
        .map(|m| m.contains_key(model_id))
        .unwrap_or(false);
    if exists {
        return Err(StudioError::new(
            ErrorCode::ModelExists,
            format!("Já existe um modelo \"{model_id}\" neste provedor."),
        ));
    }
    apply_cst(text, path, |root| {
        if let Some(providers) = providers_object(root)
            && let Some(provider) = providers.object_value(provider_id)
        {
            let models = provider.object_value_or_set("models");
            models.append(model_id, serde_to_input(entry));
        }
    })
}

pub fn update_model_text(
    text: &str,
    provider_id: &str,
    model_id: &str,
    entry: &serde_json::Value,
    path: &Path,
) -> Result<String, StudioError> {
    let doc = parse_config(text, path)?;
    require_model(&doc, provider_id, model_id)?;
    apply_cst(text, path, |root| {
        if let Some(providers) = providers_object(root)
            && let Some(provider) = providers.object_value(provider_id)
            && let Some(models) = provider.object_value("models")
            && let Some(model) = models.get(model_id)
        {
            model.set_value(serde_to_input(entry));
        }
    })
}

pub fn remove_model_text(
    text: &str,
    provider_id: &str,
    model_id: &str,
    path: &Path,
) -> Result<String, StudioError> {
    let doc = parse_config(text, path)?;
    require_model(&doc, provider_id, model_id)?;
    let next = apply_cst(text, path, |root| {
        if let Some(providers) = providers_object(root)
            && let Some(provider) = providers.object_value(provider_id)
            && let Some(models) = provider.object_value("models")
            && let Some(model) = models.get(model_id)
        {
            model.remove();
        }
    })?;
    let after = parse_config(&next, path)?;
    let empty = after["providers"][provider_id]
        .get("models")
        .and_then(|m| m.as_object())
        .map(|m| m.is_empty())
        .unwrap_or(false);
    if empty {
        return apply_cst(&next, path, |root| {
            if let Some(providers) = providers_object(root)
                && let Some(provider) = providers.object_value(provider_id)
                && let Some(models) = provider.get("models")
            {
                models.remove();
            }
        });
    }
    Ok(next)
}

/// Exclui vários modelos de um provedor numa única passada pelo CST. Se `models` ficar
/// vazio, a propriedade `models` é removida (como na exclusão individual).
/// IDs inexistentes são ignorados; se nada for removido, devolve o texto original.
pub fn remove_models_text(
    text: &str,
    provider_id: &str,
    model_ids: &[String],
    path: &Path,
) -> Result<String, StudioError> {
    let doc = parse_config(text, path)?;
    let provider = require_provider(&doc, provider_id)?;
    let models = provider.get("models").and_then(|m| m.as_object());
    let existing: Vec<&str> = model_ids
        .iter()
        .filter(|id| models.map(|m| m.contains_key(id.as_str())).unwrap_or(false))
        .map(|id| id.as_str())
        .collect();
    if existing.is_empty() {
        return Ok(text.to_string());
    }
    let next = apply_cst(text, path, |root| {
        if let Some(providers) = providers_object(root)
            && let Some(provider) = providers.object_value(provider_id)
            && let Some(models) = provider.object_value("models")
        {
            for model_id in &existing {
                if let Some(model) = models.get(model_id) {
                    model.remove();
                }
            }
        }
    })?;
    let after = parse_config(&next, path)?;
    let empty = after["providers"][provider_id]
        .get("models")
        .and_then(|m| m.as_object())
        .map(|m| m.is_empty())
        .unwrap_or(false);
    if empty {
        return apply_cst(&next, path, |root| {
            if let Some(providers) = providers_object(root)
                && let Some(provider) = providers.object_value(provider_id)
                && let Some(models) = provider.get("models")
            {
                models.remove();
            }
        });
    }
    Ok(next)
}

pub fn set_default_model_text(
    text: &str,
    selector: Option<&str>,
    path: &Path,
) -> Result<String, StudioError> {
    let doc = parse_config(text, path)?;
    let has = doc.get("model").is_some();
    match selector {
        None => {
            if !has {
                return Ok(text.to_string());
            }
            // Remove a propriedade "model" via CST para preservar comentários acima dela.
            apply_cst(text, path, |root| {
                if let Some(obj) = root.object_value()
                    && let Some(prop) = obj.get("model")
                {
                    prop.remove();
                }
            })
        }
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return set_default_model_text(text, None, path);
            }
            let current = crate::domain::normalize_default_model(&doc);
            if current == trimmed {
                return Ok(text.to_string());
            }
            apply_cst(text, path, |root| {
                let obj = root.object_value_or_set();
                if let Some(prop) = obj.get("model") {
                    prop.set_value(json!(trimmed));
                } else if let Some(first) = obj.properties().first() {
                    let _ = first;
                    // append mantém a ordem natural dos campos no fim do objeto
                    obj.append("model", json!(trimmed));
                } else {
                    obj.append("model", json!(trimmed));
                }
            })
        }
    }
}

/// Próximo nome de backup disponível: `<arquivo>.before-provider-studio-<UTC>.bak`
pub fn backup_name(path: &Path, now_unix: i64) -> PathBuf {
    let dir = path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let base = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "opencode.jsonc".into());
    let stamp = backup_stamp(now_unix);
    let mut candidate = dir.join(format!("{base}{PROVIDER_BACKUP_MARKER}{stamp}.bak"));
    let mut counter = 1;
    while candidate.exists() {
        candidate = dir.join(format!(
            "{base}{PROVIDER_BACKUP_MARKER}{stamp}-{counter}.bak"
        ));
        counter += 1;
    }
    candidate
}

/// Grava o arquivo com backup do estado atual e rename atômico a partir de um temporário.
pub struct WriteOutcome {
    pub written: bool,
    pub backup_path: Option<PathBuf>,
}

pub fn write_config_file(
    path: &Path,
    text: &str,
    backup: bool,
    dry_run: bool,
) -> Result<WriteOutcome, StudioError> {
    if dry_run {
        return Ok(WriteOutcome {
            written: false,
            backup_path: None,
        });
    }
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir).map_err(|e| {
        StudioError::new(
            ErrorCode::WriteError,
            format!("Não foi possível criar a pasta {}: {e}", dir.display()),
        )
    })?;

    let mut backup_path = None;
    if backup && path.exists() {
        let current = fs::read_to_string(path).map_err(|e| {
            StudioError::new(
                ErrorCode::ReadError,
                format!("Não foi possível ler {}: {e}", path.display()),
            )
        })?;
        if current != text {
            let target = backup_name(path, unix_now());
            fs::write(&target, current.as_bytes()).map_err(|e| {
                StudioError::new(
                    ErrorCode::WriteError,
                    format!("Não foi possível criar o backup {}: {e}", target.display()),
                )
            })?;
            backup_path = Some(target);
        }
    }

    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "opencode.jsonc".into());
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp = dir.join(format!(".{file_name}.{pid}.{nanos}.tmp"));
    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp);
        return Err(StudioError::new(
            ErrorCode::WriteError,
            format!(
                "Não foi possível escrever o temporário {}: {error}",
                temp.display()
            ),
        ));
    }
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(StudioError::new(
            ErrorCode::WriteError,
            format!("Não foi possível substituir {}: {error}", path.display()),
        ));
    }
    Ok(WriteOutcome {
        written: true,
        backup_path,
    })
}

pub fn is_provider_backup_name(base_config_name: &str, name: &str) -> bool {
    name.starts_with(&format!("{base_config_name}{PROVIDER_BACKUP_MARKER}"))
        && name.ends_with(".bak")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jsonc_e_erro_com_linha() {
        let path = Path::new("teste.jsonc");
        let doc = parse_config("{\n  // comentário\n  \"model\": \"a/b\",\n}\n", path).unwrap();
        assert_eq!(doc["model"], serde_json::json!("a/b"));
        let err = parse_config("{\n  \"a\": \n  \"b\": 1\n}", path).unwrap_err();
        assert_eq!(err.code, ErrorCode::ParseError);
        assert_eq!(err.line, Some(3));
        assert!(err.message.contains("linha 3"));
        assert!(
            parse_config("   \n", path)
                .unwrap()
                .as_object()
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn expande_til_e_mantem_caminho_absoluto() {
        let home = env::var("USERPROFILE")
            .or_else(|_| env::var("HOME"))
            .unwrap();
        assert_eq!(
            crate::config_file::expand_tilde("~/x/y"),
            PathBuf::from(&home).join("x/y")
        );
        assert_eq!(crate::config_file::expand_tilde("~"), PathBuf::from(&home));
        assert_eq!(
            crate::config_file::expand_tilde("C:/x"),
            PathBuf::from("C:/x")
        );
    }

    #[test]
    fn nomes_de_backup_unicos_no_mesmo_segundo() {
        let dir = env::temp_dir().join(format!("studio-bkp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("opencode.jsonc");
        fs::write(&target, "{}").unwrap();
        let first = backup_name(&target, 0);
        assert!(
            first
                .to_string_lossy()
                .ends_with("opencode.jsonc.before-provider-studio-19700101-000000.bak")
        );
        fs::write(&first, "{}").unwrap();
        let second = backup_name(&target, 0);
        assert_ne!(first, second);
        assert_eq!(
            second.file_name().unwrap().to_string_lossy(),
            "opencode.jsonc.before-provider-studio-19700101-000000-1.bak"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn escrita_atomica_e_backup() {
        let dir = env::temp_dir().join(format!("studio-write-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let target = dir.join("opencode.jsonc");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&target, "{\"a\":1}").unwrap();
        let out = write_config_file(&target, "{\"a\":2}", true, false).unwrap();
        assert!(out.written);
        assert_eq!(fs::read_to_string(&target).unwrap(), "{\"a\":2}");
        let backup = out.backup_path.unwrap();
        assert_eq!(fs::read_to_string(&backup).unwrap(), "{\"a\":1}");
        // dry-run não altera
        let out = write_config_file(&target, "{\"a\":3}", true, true).unwrap();
        assert!(!out.written);
        assert!(out.backup_path.is_none());
        assert_eq!(fs::read_to_string(&target).unwrap(), "{\"a\":2}");
        let _ = fs::remove_dir_all(&dir);
    }
}
