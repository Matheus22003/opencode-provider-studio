//! Domínio: resumo de provedores/modelos, regras de política `provider.use`,
//! validação dos formulários e construção dos blocos gravados no JSONC.

use crate::error::StudioError;

pub const MODEL_TYPES: &[&str] = &[
    "chat",
    "decision",
    "image",
    "video",
    "realtime",
    "embedding",
    "transcription",
];

const RESERVED_KEYS: &[&str] = &["__proto__", "constructor", "prototype"];

pub fn is_reserved_key(id: &str) -> bool {
    RESERVED_KEYS.contains(&id)
}

pub fn is_object(value: &serde_json::Value) -> bool {
    value.is_object()
}

/// Nome amigável de exibição do tipo de modelo.
pub fn model_type_label(kind: &str) -> &'static str {
    match kind {
        "chat" => "chat (aparece para sessões)",
        "decision" => "decision",
        "image" => "image",
        "video" => "video",
        "realtime" => "realtime (voz em tempo real)",
        "embedding" => "embedding",
        "transcription" => "transcription (áudio para texto)",
        _ => "chat",
    }
}

pub fn is_http_url(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace()) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return false;
    }
    match url_host(trimmed) {
        Some(host) => !host.is_empty(),
        None => false,
    }
}

fn url_host(value: &str) -> Option<String> {
    let rest = value.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or(authority);
    let host = host.split(':').next().unwrap_or("");
    Some(host.to_string())
}

/// Curingas à la OpenCode: `*` = qualquer sequência, `?` = um caractere.
pub fn pattern_matches(pattern: &str, value: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let v: Vec<char> = value.chars().collect();
    let (mut pi, mut vi) = (0usize, 0usize);
    let (mut star_p, mut star_v) = (usize::MAX, 0usize);
    while vi < v.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == v[vi]) {
            pi += 1;
            vi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = pi;
            star_v = vi;
            pi += 1;
        } else if star_p != usize::MAX {
            pi = star_p + 1;
            star_v += 1;
            vi = star_v;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn rule_fields(rule: &serde_json::Value) -> Option<(&str, &str, &str)> {
    if !rule.is_object() {
        return None;
    }
    let action = rule.get("action").and_then(|v| v.as_str())?;
    let resource = rule.get("resource").and_then(|v| v.as_str())?;
    let effect = rule.get("effect").and_then(|v| v.as_str())?;
    Some((action, resource, effect))
}

fn rule_exists_exact(rule: &serde_json::Value, id: &str) -> bool {
    match rule_fields(rule) {
        Some(("provider.use", resource, effect)) => {
            resource == id && (effect == "deny" || effect == "allow")
        }
        _ => false,
    }
}

fn rule_is_provider_rule(rule: &serde_json::Value, id: &str, exact: bool) -> bool {
    match rule_fields(rule) {
        Some(("provider.use", resource, effect)) if effect == "deny" || effect == "allow" => {
            if exact {
                resource == id
            } else {
                pattern_matches(resource, id)
            }
        }
        _ => false,
    }
}

fn policy_list(policies: &serde_json::Value) -> Vec<serde_json::Value> {
    policies
        .as_array()
        .map(|items| items.iter().filter(|r| r.is_object()).cloned().collect())
        .unwrap_or_default()
}

/// Mesma regra do OpenCode: a última regra aplicável vence.
#[derive(Debug, Clone)]
pub struct ProviderAccess {
    pub denied: bool,
    /// `Some("provider")` quando a própria regra do provedor nega;
    /// `Some("policy")` quando uma política ampla (ex.: `*`) nega.
    pub denied_by: Option<&'static str>,
    pub rule_resource: Option<String>,
    pub exact_rules: usize,
    pub has_own_rule: bool,
}

pub fn provider_access(policies: &serde_json::Value, id: &str) -> ProviderAccess {
    let list = policy_list(policies);
    let mut denied = false;
    let mut denied_by = None;
    let mut rule_resource = None;
    let mut exact_rules = 0usize;
    let mut has_own_rule = false;
    for rule in &list {
        if rule_exists_exact(rule, id) {
            exact_rules += 1;
        }
        if !rule_is_provider_rule(rule, id, false) {
            continue;
        }
        if let Some(("provider.use", resource, effect)) = rule_fields(rule) {
            denied = effect == "deny";
            if denied {
                denied_by = Some(if resource == id { "provider" } else { "policy" });
                rule_resource = Some(resource.to_string());
            } else {
                denied_by = None;
                rule_resource = None;
            }
            has_own_rule = resource == id;
        }
    }
    ProviderAccess {
        denied,
        denied_by,
        rule_resource,
        exact_rules,
        has_own_rule,
    }
}

#[derive(Debug, Clone)]
pub struct ProviderSummary {
    pub id: String,
    pub name: String,
    pub package: String,
    pub base_url: String,
    pub env: Vec<String>,
    pub headers: Vec<(String, String)>,
    pub body: serde_json::Map<String, serde_json::Value>,
    pub models: Vec<ModelSummary>,
    pub enabled: bool,
    pub denied_by: Option<&'static str>,
    pub policy_resource: Option<String>,
    pub has_own_policy: bool,
    pub catalog: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ModelSummary {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub model_id: String,
    pub disabled: bool,
    pub context: Option<u64>,
    pub output: Option<u64>,
    pub tools: Option<bool>,
    pub variants: Vec<VariantSummary>,
}

#[derive(Debug, Clone)]
pub struct VariantSummary {
    pub id: String,
    pub effort: String,
}

#[derive(Debug, Clone, Default)]
pub struct ConfigSummary {
    pub providers: Vec<ProviderSummary>,
    pub default_model: String,
    pub policy_count: usize,
}

fn is_catalog_provider(raw: &serde_json::Value) -> bool {
    let has_package = raw
        .get("package")
        .and_then(|v| v.as_str())
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    let has_url = raw
        .get("settings")
        .and_then(|s| s.get("baseURL"))
        .and_then(|v| v.as_str())
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    !has_package && !has_url
}

fn string_list(value: Option<&serde_json::Value>) -> Vec<String> {
    match value {
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .collect(),
        _ => Vec::new(),
    }
}

fn number_u64(value: Option<&serde_json::Value>) -> Option<u64> {
    match value {
        Some(serde_json::Value::Number(num)) => num.as_u64().or_else(|| {
            num.as_f64()
                .filter(|f| f.is_finite() && *f >= 0.0 && f.fract() == 0.0)
                .map(|f| f as u64)
        }),
        _ => None,
    }
}

pub fn summarize_models(provider: &serde_json::Value) -> Vec<ModelSummary> {
    let Some(models) = provider.get("models").and_then(|m| m.as_object()) else {
        return Vec::new();
    };
    models
        .iter()
        .map(|(id, raw)| {
            let entry = raw.as_object();
            let caps = entry
                .and_then(|e| e.get("capabilities"))
                .and_then(|c| c.as_object());
            let limit = entry
                .and_then(|e| e.get("limit"))
                .and_then(|c| c.as_object());
            let variants = entry
                .and_then(|e| e.get("variants"))
                .and_then(|v| v.as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|variant| {
                            let obj = variant.as_object()?;
                            let vid = obj.get("id").and_then(|v| v.as_str())?;
                            let effort = obj
                                .get("settings")
                                .and_then(|s| s.get("reasoningEffort"))
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            Some(VariantSummary {
                                id: vid.to_string(),
                                effort,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let tools = caps.and_then(|c| c.get("tools")).and_then(|v| v.as_bool());
            ModelSummary {
                id: id.clone(),
                name: entry
                    .and_then(|e| e.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                kind: entry
                    .and_then(|e| e.get("type"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("chat")
                    .to_string(),
                model_id: entry
                    .and_then(|e| e.get("modelID"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                disabled: entry
                    .and_then(|e| e.get("disabled"))
                    .and_then(|v| v.as_bool())
                    == Some(true),
                context: number_u64(limit.and_then(|l| l.get("context"))),
                output: number_u64(limit.and_then(|l| l.get("output"))),
                tools,
                variants,
            }
        })
        .collect()
}

pub fn normalize_default_model(doc: &serde_json::Value) -> String {
    match doc.get("model") {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Object(map)) => {
            let provider = map.get("providerID").and_then(|v| v.as_str()).unwrap_or("");
            let model = map.get("model").and_then(|v| v.as_str()).unwrap_or("");
            if provider.is_empty() {
                String::new()
            } else {
                format!("{provider}/{model}")
            }
        }
        _ => String::new(),
    }
}

pub fn summarize_config(doc: &serde_json::Value) -> ConfigSummary {
    let mut providers = Vec::new();
    if let Some(map) = doc.get("providers").and_then(|p| p.as_object()) {
        for (id, raw) in map {
            if !raw.is_object() {
                continue;
            }
            let access =
                provider_access(doc.get("policies").unwrap_or(&serde_json::Value::Null), id);
            let env = string_list(raw.get("env"));
            let headers = raw
                .get("headers")
                .and_then(|h| h.as_object())
                .map(|h| {
                    h.iter()
                        .map(|(k, v)| {
                            let sv = match v {
                                serde_json::Value::String(s) => s.clone(),
                                other => other.to_string(),
                            };
                            (k.clone(), sv)
                        })
                        .collect()
                })
                .unwrap_or_default();
            let body = raw
                .get("body")
                .and_then(|b| b.as_object())
                .cloned()
                .unwrap_or_default();
            let package = raw
                .get("package")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let base_url = raw
                .get("settings")
                .and_then(|s| s.get("baseURL"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            providers.push(ProviderSummary {
                id: id.clone(),
                name: raw
                    .get("name")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(id)
                    .to_string(),
                package,
                base_url,
                env,
                headers,
                body,
                models: summarize_models(raw),
                enabled: !access.denied,
                denied_by: access.denied_by,
                policy_resource: access.rule_resource.clone(),
                has_own_policy: access.exact_rules > 0,
                catalog: is_catalog_provider(raw),
            });
        }
    }
    ConfigSummary {
        providers,
        default_model: normalize_default_model(doc),
        policy_count: policy_list(doc.get("policies").unwrap_or(&serde_json::Value::Null)).len(),
    }
}

// ---------------------------------------------------------------------------
// Validação dos formulários
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct ProviderInput {
    pub id: String,
    pub name: String,
    pub catalog: bool,
    pub package: String,
    pub base_url: String,
    pub env: Vec<String>,
    pub headers: Vec<(String, String)>,
    pub body: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default)]
pub struct ValidProvider {
    pub id: String,
    pub name: String,
    pub catalog: bool,
    pub package: String,
    pub base_url: String,
    pub env: Vec<String>,
    pub headers: Vec<(String, String)>,
    pub body: serde_json::Map<String, serde_json::Value>,
}

pub struct ProviderContext<'a> {
    pub editing: bool,
    pub current_id: &'a str,
    pub existing_ids: &'a [String],
    pub existing_catalog: bool,
}

pub fn split_env_text(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect()
}

fn is_env_name(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_id(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

pub fn validate_provider(
    input: &ProviderInput,
    ctx: &ProviderContext<'_>,
) -> Result<ValidProvider, StudioError> {
    let mut errors: Vec<String> = Vec::new();
    let id = if ctx.editing {
        ctx.current_id.to_string()
    } else {
        input.id.trim().to_string()
    };
    let name = input.name.trim().to_string();

    if !ctx.editing {
        if id.is_empty() {
            errors.push("Informe o ID do provedor.".into());
        } else if id.contains('/') || id.contains('#') {
            errors.push("O ID não pode conter / nem #.".into());
        } else if id.chars().any(|c| c.is_whitespace()) {
            errors.push("O ID não pode conter espaços.".into());
        } else if !is_id(&id) {
            errors.push("O ID contém caracteres inválidos (use letras, números, ponto, hífen ou sublinhado).".into());
        } else if id.chars().count() > 80 {
            errors.push("O ID do provedor é longo demais.".into());
        } else if is_reserved_key(&id) {
            errors.push("Esse ID é reservado.".into());
        } else if ctx.existing_ids.iter().any(|existing| existing == &id) {
            errors.push(format!("Já existe um provedor com o ID \"{id}\"."));
        }
    }
    if input.catalog && ctx.editing && !ctx.existing_catalog {
        errors.push(
            "Um provedor com pacote/URL próprios não pode ser convertido em provedor do catálogo."
                .into(),
        );
    }

    if name.is_empty() {
        errors.push("Informe o nome de exibição.".into());
    } else if name.chars().count() > 120 {
        errors.push("O nome de exibição é longo demais.".into());
    }

    let package = if input.catalog {
        String::new()
    } else {
        input.package.trim().to_string()
    };
    let base_url = if input.catalog {
        String::new()
    } else {
        input.base_url.trim().to_string()
    };
    if !input.catalog {
        if package.is_empty() {
            errors.push("Informe o pacote do provedor.".into());
        } else if package.chars().any(|c| c.is_whitespace()) {
            errors.push("O pacote não pode conter espaços.".into());
        }
        if base_url.is_empty() {
            errors.push("Informe a URL base (baseURL).".into());
        } else if !is_http_url(&base_url) {
            errors.push("A URL base deve ser http:// ou https:// válida.".into());
        }
    }

    let mut seen_env: Vec<String> = Vec::new();
    for entry in &input.env {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        if seen_env.iter().any(|e| e == trimmed) {
            errors.push(format!("Variável de ambiente repetida: {trimmed}."));
        } else if !is_env_name(trimmed) {
            errors.push(format!("Nome de variável de ambiente inválido: {trimmed}."));
        }
        seen_env.push(trimmed.to_string());
    }

    let mut headers = Vec::new();
    for (key, value) in &input.headers {
        let k = key.trim();
        let v = value.trim();
        if k.is_empty() && v.is_empty() {
            continue;
        }
        if k.is_empty() {
            errors.push("Todo cabeçalho precisa de um nome.".into());
        } else if k.chars().any(|c| c.is_whitespace()) {
            errors.push(format!("Nome de cabeçalho inválido: {k}."));
        } else {
            headers.push((k.to_string(), v.to_string()));
        }
    }

    let mut body = serde_json::Map::new();
    for (key, value) in &input.body {
        let k = key.trim();
        if k.is_empty() {
            errors.push("Os campos extras do corpo precisam de nome.".into());
        } else if k.contains('\n') || k.contains('\r') {
            errors.push("Nome de campo do corpo inválido.".into());
        } else {
            body.insert(k.to_string(), value.clone());
        }
    }

    if !errors.is_empty() {
        return Err(StudioError::validation(errors));
    }
    Ok(ValidProvider {
        id,
        name,
        catalog: input.catalog,
        package,
        base_url,
        env: seen_env,
        headers,
        body,
    })
}

fn object_or_empty() -> serde_json::Map<String, serde_json::Value> {
    serde_json::Map::new()
}

/// Constrói o bloco `providers.<id>` preservando campos não editados pelo formulário.
pub fn build_provider_entry(
    existing: &serde_json::Value,
    value: &ValidProvider,
) -> serde_json::Value {
    let mut entry = existing
        .as_object()
        .cloned()
        .unwrap_or_else(object_or_empty);
    entry.insert("name".into(), serde_json::Value::String(value.name.clone()));

    if value.env.is_empty() {
        entry.remove("env");
    } else {
        entry.insert(
            "env".into(),
            serde_json::Value::Array(
                value
                    .env
                    .iter()
                    .map(|e| serde_json::Value::String(e.clone()))
                    .collect(),
            ),
        );
    }

    if value.catalog {
        entry.remove("package");
        let current_settings = entry.get("settings").and_then(|s| s.as_object()).cloned();
        if let Some(mut settings) = current_settings {
            settings.remove("baseURL");
            if settings.is_empty() {
                entry.remove("settings");
            } else {
                entry.insert("settings".into(), serde_json::Value::Object(settings));
            }
        } else {
            entry.remove("settings");
        }
    } else {
        entry.insert(
            "package".into(),
            serde_json::Value::String(value.package.clone()),
        );
        let mut settings = entry
            .get("settings")
            .and_then(|s| s.as_object())
            .cloned()
            .unwrap_or_else(object_or_empty);
        settings.insert(
            "baseURL".into(),
            serde_json::Value::String(value.base_url.clone()),
        );
        entry.insert("settings".into(), serde_json::Value::Object(settings));
    }

    if value.headers.is_empty() {
        entry.remove("headers");
    } else {
        let mut headers = serde_json::Map::new();
        for (k, v) in &value.headers {
            headers.insert(k.clone(), serde_json::Value::String(v.clone()));
        }
        entry.insert("headers".into(), serde_json::Value::Object(headers));
    }

    if value.body.is_empty() {
        entry.remove("body");
    } else {
        entry.insert("body".into(), serde_json::Value::Object(value.body.clone()));
    }

    if !entry.get("models").map(|m| m.is_object()).unwrap_or(false) {
        entry.insert(
            "models".into(),
            serde_json::Value::Object(object_or_empty()),
        );
    }
    serde_json::Value::Object(entry)
}

// ---------------------------------------------------------------------------
// Modelos
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct VariantInput {
    pub id: String,
    pub effort: String,
}

#[derive(Debug, Clone, Default)]
pub struct ModelInput {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub model_id: String,
    /// Texto do campo de contexto (vazio = não definir).
    pub context: String,
    /// Texto do campo de saída máxima (vazio = não definir).
    pub output: String,
    /// `Some(true/false)` força `capabilities.tools`; `None` = padrão do pacote/catálogo.
    pub tools: Option<bool>,
    pub variants: Vec<VariantInput>,
}

#[derive(Debug, Clone)]
pub struct ValidModel {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub model_id: String,
    pub context: Option<u64>,
    pub output: Option<u64>,
    pub tools: Option<bool>,
    pub variants: Vec<VariantInput>,
}

pub struct ModelContext<'a> {
    pub editing: bool,
    pub current_id: &'a str,
    pub existing_ids: &'a [String],
}

fn parse_tokens(text: &str, label: &str, errors: &mut Vec<String>) -> Option<u64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let digits_ok = !trimmed.is_empty() && trimmed.chars().all(|c| c.is_ascii_digit());
    if !digits_ok {
        errors.push(format!(
            "{label} deve ser um número inteiro positivo (em tokens)."
        ));
        return None;
    }
    match trimmed.parse::<u64>() {
        Ok(value) if value > 0 && value <= 9_007_199_254_740_991 => Some(value),
        _ => {
            errors.push(format!(
                "{label} deve ser um número inteiro positivo (em tokens)."
            ));
            None
        }
    }
}

pub fn validate_model(
    input: &ModelInput,
    ctx: &ModelContext<'_>,
) -> Result<ValidModel, StudioError> {
    let mut errors: Vec<String> = Vec::new();
    let id = if ctx.editing {
        ctx.current_id.to_string()
    } else {
        input.id.trim().to_string()
    };
    let name = input.name.trim().to_string();
    let kind = {
        let t = input.kind.trim();
        if t.is_empty() {
            "chat".to_string()
        } else {
            t.to_string()
        }
    };
    let model_id = input.model_id.trim().to_string();

    if !ctx.editing {
        if id.is_empty() {
            errors.push("Informe o ID do modelo.".into());
        } else if id.contains('#') {
            errors.push("O ID do modelo não pode conter # (reservado para variantes).".into());
        } else if id.chars().any(|c| c.is_whitespace()) {
            errors.push("O ID do modelo não pode conter espaços.".into());
        } else if id.chars().count() > 160 {
            errors.push("O ID do modelo é longo demais.".into());
        } else if is_reserved_key(&id) {
            errors.push("Esse ID de modelo é reservado.".into());
        } else if ctx.existing_ids.iter().any(|existing| existing == &id) {
            errors.push(format!("Já existe um modelo \"{id}\" neste provedor."));
        }
    }
    if name.chars().count() > 120 {
        errors.push("O nome do modelo é longo demais.".into());
    }
    if !MODEL_TYPES.contains(&kind.as_str()) {
        errors.push("Tipo de modelo inválido.".into());
    }
    if model_id.chars().any(|c| c.is_whitespace()) {
        errors.push("O ID enviado ao provedor (modelID) não pode conter espaços.".into());
    }
    if model_id.chars().count() > 200 {
        errors.push("O modelID é longo demais.".into());
    }

    let context = parse_tokens(&input.context, "Contexto", &mut errors);
    let output = parse_tokens(&input.output, "Saída máxima", &mut errors);
    if let (Some(ctx_value), Some(out_value)) = (context, output)
        && out_value > ctx_value
    {
        errors.push("A saída máxima não pode ser maior que o contexto.".into());
    }

    if input.variants.len() > 20 {
        errors.push("Use no máximo 20 variantes por modelo.".into());
    }
    let mut variants: Vec<VariantInput> = Vec::new();
    let mut seen_variants: Vec<String> = Vec::new();
    for variant in input.variants.iter().take(20) {
        let vid = variant.id.trim().to_string();
        let effort = variant.effort.trim().to_string();
        if vid.is_empty() {
            if !effort.is_empty() {
                errors.push("Toda variante precisa de um ID.".into());
            }
            continue;
        }
        if vid.chars().any(|c| c.is_whitespace()) {
            errors.push(format!(
                "O ID da variante \"{vid}\" não pode conter espaços."
            ));
        }
        if vid.chars().count() > 60 {
            errors.push("O ID de uma variante é longo demais.".into());
        }
        if seen_variants.iter().any(|v| v == &vid) {
            errors.push(format!("Variante repetida: \"{vid}\"."));
        }
        seen_variants.push(vid.clone());
        if effort.chars().any(|c| c.is_whitespace()) || effort.chars().count() > 40 {
            errors.push(format!("Esforço inválido na variante \"{vid}\"."));
        }
        variants.push(VariantInput { id: vid, effort });
    }

    if !errors.is_empty() {
        return Err(StudioError::validation(errors));
    }
    Ok(ValidModel {
        id,
        name,
        kind,
        model_id,
        context,
        output,
        tools: input.tools,
        variants,
    })
}

fn set_capability_tools(
    entry: &mut serde_json::Map<String, serde_json::Value>,
    tools: Option<bool>,
) {
    let capabilities = entry
        .get("capabilities")
        .and_then(|c| c.as_object())
        .cloned()
        .unwrap_or_else(object_or_empty);
    match tools {
        Some(value) => {
            let mut caps = capabilities;
            caps.insert("tools".into(), serde_json::Value::Bool(value));
            entry.insert("capabilities".into(), serde_json::Value::Object(caps));
        }
        None => {
            if entry
                .get("capabilities")
                .map(|c| c.is_object())
                .unwrap_or(false)
            {
                let mut caps = capabilities;
                caps.remove("tools");
                if caps.is_empty() {
                    entry.remove("capabilities");
                } else {
                    entry.insert("capabilities".into(), serde_json::Value::Object(caps));
                }
            }
        }
    }
}

/// Constrói a entrada `providers.<id>.models.<modelId>` preservando campos extras
/// e o campo `disabled` (ocultar/mostrar é uma ação separada).
pub fn build_model_entry(existing: &serde_json::Value, value: &ValidModel) -> serde_json::Value {
    let mut entry = existing
        .as_object()
        .cloned()
        .unwrap_or_else(object_or_empty);

    if value.name.is_empty() {
        entry.remove("name");
    } else {
        entry.insert("name".into(), serde_json::Value::String(value.name.clone()));
    }

    if value.kind == "chat" || value.kind.is_empty() {
        entry.remove("type");
    } else {
        entry.insert("type".into(), serde_json::Value::String(value.kind.clone()));
    }

    if value.model_id.is_empty() || value.model_id == value.id {
        entry.remove("modelID");
    } else {
        entry.insert(
            "modelID".into(),
            serde_json::Value::String(value.model_id.clone()),
        );
    }

    if value.context.is_some() || value.output.is_some() {
        let mut limit = entry
            .get("limit")
            .and_then(|l| l.as_object())
            .cloned()
            .unwrap_or_else(object_or_empty);
        match value.context {
            Some(context) => {
                limit.insert("context".into(), serde_json::Value::from(context));
            }
            None => {
                limit.remove("context");
            }
        }
        match value.output {
            Some(output) => {
                limit.insert("output".into(), serde_json::Value::from(output));
            }
            None => {
                limit.remove("output");
            }
        }
        if limit.is_empty() {
            entry.remove("limit");
        } else {
            entry.insert("limit".into(), serde_json::Value::Object(limit));
        }
    } else {
        entry.remove("limit");
    }

    set_capability_tools(&mut entry, value.tools);

    if value.variants.is_empty() {
        entry.remove("variants");
    } else {
        let previous: Vec<serde_json::Value> = entry
            .get("variants")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let next: Vec<serde_json::Value> = value
            .variants
            .iter()
            .map(|variant| {
                let old = previous
                    .iter()
                    .find(|item| {
                        item.get("id").and_then(|v| v.as_str()) == Some(variant.id.as_str())
                    })
                    .and_then(|item| item.as_object())
                    .cloned()
                    .unwrap_or_else(object_or_empty);
                let mut settings = old
                    .get("settings")
                    .and_then(|s| s.as_object())
                    .cloned()
                    .unwrap_or_else(object_or_empty);
                if variant.effort.is_empty() {
                    // Mantém um esforço já existente quando o formulário não define outro.
                } else {
                    settings.insert(
                        "reasoningEffort".into(),
                        serde_json::Value::String(variant.effort.clone()),
                    );
                }
                let mut item = old;
                item.insert("id".into(), serde_json::Value::String(variant.id.clone()));
                if settings.is_empty() {
                    item.remove("settings");
                } else {
                    item.insert("settings".into(), serde_json::Value::Object(settings));
                }
                serde_json::Value::Object(item)
            })
            .collect();
        entry.insert("variants".into(), serde_json::Value::Array(next));
    }

    serde_json::Value::Object(entry)
}

/// Valida o seletor `provedor/modelo` do campo `model`.
pub fn parse_selector(selector: &str) -> Result<(String, String), StudioError> {
    let trimmed = selector.trim();
    let Some((provider, model)) = trimmed.split_once('/') else {
        return Err(StudioError::new(
            crate::error::ErrorCode::Validation,
            "Use o formato provedor/modelo.",
        ));
    };
    if provider.is_empty() {
        return Err(StudioError::new(
            crate::error::ErrorCode::Validation,
            "Use o formato provedor/modelo.",
        ));
    }
    Ok((provider.to_string(), model.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn curingas() {
        assert!(pattern_matches("company-*", "company-us"));
        assert!(!pattern_matches("company-*", "other"));
        assert!(!pattern_matches("a.b", "aXb"));
        assert!(pattern_matches("a.b", "a.b"));
        assert!(pattern_matches("?", "x"));
        assert!(!pattern_matches("?", "xy"));
        assert!(pattern_matches("*", "qualquer/coisa"));
        assert!(pattern_matches("demo", "demo"));
        assert!(!pattern_matches("demo", "demo?"));
    }

    #[test]
    fn url_http() {
        assert!(is_http_url("https://api.exemplo.com/v1"));
        assert!(is_http_url("http://127.0.0.1:8000/v1"));
        assert!(!is_http_url("ftp://x"));
        assert!(!is_http_url("https://"));
        assert!(!is_http_url("https://a b/v1"));
        assert!(!is_http_url("api.exemplo.com/v1"));
    }

    #[test]
    fn acesso_last_rule_wins() {
        let empty = json!([]);
        let access = provider_access(&empty, "demo");
        assert!(!access.denied);

        let policies = json!([
            {"action":"provider.use","resource":"demo","effect":"deny"},
            {"action":"provider.use","resource":"demo","effect":"allow"}
        ]);
        assert!(!provider_access(&policies, "demo").denied);

        let policies = json!([
            {"action":"provider.use","resource":"*","effect":"deny"},
            {"action":"provider.use","resource":"demo","effect":"allow"}
        ]);
        let access = provider_access(&policies, "demo");
        assert!(!access.denied);
        assert!(!access.denied_by.is_some());
        let other = provider_access(&policies, "outro");
        assert!(other.denied);
        assert_eq!(other.denied_by, Some("policy"));
        assert_eq!(other.rule_resource.as_deref(), Some("*"));
    }

    #[test]
    fn valida_provedor_com_erros() {
        let input = ProviderInput {
            id: "bad id/1".into(),
            name: "  ".into(),
            catalog: false,
            package: "".into(),
            base_url: "ftp://x".into(),
            env: vec!["9BAD".into(), "OK".into(), "OK".into()],
            headers: vec![("bad name".into(), "1".into())],
            body: serde_json::Map::new(),
        };
        let ctx = ProviderContext {
            editing: false,
            current_id: "",
            existing_ids: &["demo".to_string()],
            existing_catalog: false,
        };
        let err = validate_provider(&input, &ctx).unwrap_err();
        let text = err.errors.join(" | ");
        assert!(text.contains("ID"), "{text}");
        assert!(text.contains("nome"), "{text}");
        assert!(text.contains("pacote"), "{text}");
        assert!(text.contains("URL base"), "{text}");
        assert!(text.contains("repetida"), "{text}");
        assert!(text.contains("inválido"), "{text}");
    }

    #[test]
    fn provedor_catalogo_sem_pacote_ou_url() {
        let input = ProviderInput {
            id: "anthropic".into(),
            name: "Anthropic".into(),
            catalog: true,
            ..Default::default()
        };
        let ctx = ProviderContext {
            editing: false,
            current_id: "",
            existing_ids: &[],
            existing_catalog: false,
        };
        assert!(validate_provider(&input, &ctx).is_ok());
    }

    #[test]
    fn entrada_provedor_preserva_extras() {
        let existing = json!({
            "extra": true,
            "settings": {"timeout": 1000},
            "headers": {"Old": "x"},
            "models": {"a": {}},
            "disabled": null
        });
        let value = ValidProvider {
            id: "demo".into(),
            name: "Demo".into(),
            catalog: false,
            package: "pkg".into(),
            base_url: "https://d/v1".into(),
            env: vec!["KEY".into()],
            headers: vec![("New".into(), "y".into())],
            body: [("store".to_string(), json!(false))].into_iter().collect(),
        };
        let entry = build_provider_entry(&existing, &value);
        assert_eq!(entry["extra"], json!(true));
        assert_eq!(
            entry["settings"],
            json!({"timeout": 1000, "baseURL": "https://d/v1"})
        );
        assert_eq!(entry["headers"], json!({"New": "y"}));
        assert_eq!(entry["body"], json!({"store": false}));
        assert_eq!(entry["env"], json!(["KEY"]));
        assert_eq!(entry["models"], json!({"a": {}}));
    }

    #[test]
    fn entrada_catalogo_limpa_campos() {
        let existing = json!({
            "package": "pkg",
            "settings": {"baseURL": "https://x/v1", "timeout": 500},
            "headers": {"A": "b"},
            "body": {"x": 1},
            "models": {}
        });
        let value = ValidProvider {
            id: "demo".into(),
            name: "Demo".into(),
            catalog: true,
            ..Default::default()
        };
        let entry = build_provider_entry(&existing, &value);
        assert!(entry.get("package").is_none());
        assert_eq!(entry["settings"], json!({"timeout": 500}));
        assert!(entry.get("headers").is_none());
        assert!(entry.get("body").is_none());
    }

    #[test]
    fn valida_modelo() {
        let input = ModelInput {
            id: "gpt-6.1-sol".into(),
            name: "GPT-6.1 Sol".into(),
            kind: "chat".into(),
            model_id: "".into(),
            context: "200000".into(),
            output: "32000".into(),
            tools: None,
            variants: vec![VariantInput {
                id: "high".into(),
                effort: "high".into(),
            }],
        };
        let ctx = ModelContext {
            editing: false,
            current_id: "",
            existing_ids: &[],
        };
        let value = validate_model(&input, &ctx).unwrap();
        assert_eq!(value.context, Some(200_000));
        assert_eq!(value.output, Some(32_000));
        assert_eq!(value.variants.len(), 1);

        let bad = ModelInput {
            id: "bad#id".into(),
            context: "1.5".into(),
            output: "-3".into(),
            variants: vec![
                VariantInput {
                    id: "high".into(),
                    effort: "high".into(),
                },
                VariantInput {
                    id: "high".into(),
                    effort: "low".into(),
                },
                VariantInput {
                    id: " ".into(),
                    effort: "x".into(),
                },
            ],
            ..Default::default()
        };
        let err = validate_model(&bad, &ctx).unwrap_err();
        let text = err.errors.join(" | ");
        assert!(text.contains('#'), "{text}");
        assert!(text.contains("Contexto"), "{text}");
        assert!(text.contains("Saída"), "{text}");
        assert!(text.contains("repetida"), "{text}");
        assert!(text.contains("precisa de um ID"), "{text}");

        let big = ModelInput {
            context: "100".into(),
            output: "200".into(),
            ..Default::default()
        };
        let err = validate_model(&big, &ctx).unwrap_err();
        assert!(err.errors.join(" ").contains("maior que o contexto"));
    }

    #[test]
    fn entrada_modelo_preserva_extras_variantes_e_disabled() {
        let existing = json!({
            "extra": {"keep": 1},
            "limit": {"context": 1000, "output": 100},
            "capabilities": {"tools": true, "input": ["text"]},
            "variants": [
                {"id": "high", "settings": {"reasoningEffort": "high", "reasoningSummary": "auto"}},
                {"id": "old", "settings": {}}
            ],
            "disabled": true
        });
        let value = ValidModel {
            id: "gpt-6.1-sol".into(),
            name: "".into(),
            kind: "chat".into(),
            model_id: "".into(),
            context: Some(200_000),
            output: Some(32_000),
            tools: None,
            variants: vec![VariantInput {
                id: "high".into(),
                effort: "max".into(),
            }],
        };
        let entry = build_model_entry(&existing, &value);
        assert_eq!(entry["extra"], json!({"keep": 1}));
        assert_eq!(entry["limit"], json!({"context": 200000, "output": 32000}));
        assert_eq!(entry["capabilities"], json!({"input": ["text"]}));
        assert_eq!(
            entry["variants"],
            json!([{"id": "high", "settings": {"reasoningEffort": "max", "reasoningSummary": "auto"}}])
        );
        assert_eq!(entry["disabled"], json!(true));
    }

    #[test]
    fn entrada_modelo_minima_remove_campos() {
        let existing =
            json!({"name": "Old", "type": "image", "modelID": "x", "limit": {"context": 1}});
        let value = ValidModel {
            id: "m".into(),
            name: "".into(),
            kind: "chat".into(),
            model_id: "".into(),
            context: None,
            output: None,
            tools: Some(true),
            variants: vec![],
        };
        let entry = build_model_entry(&existing, &value);
        assert_eq!(entry, json!({"capabilities": {"tools": true}}));
    }

    #[test]
    fn resumo_config() {
        let doc = json!({
            "model": {"providerID": "demo", "model": "a"},
            "providers": {
                "demo": {
                    "name": "Demo", "package": "pkg",
                    "settings": {"baseURL": "https://d/v1"},
                    "env": ["K"], "headers": {"H": "1"}, "body": {"x": 1},
                    "models": {
                        "a": {"name": "A", "limit": {"context": 1000, "output": 100}, "capabilities": {"tools": true},
                              "variants": [{"id": "high", "settings": {"reasoningEffort": "high"}}]},
                        "b": {"disabled": true, "type": "image", "modelID": "real-b"}
                    }
                },
                "cat": {"name": "Catálogo"}
            },
            "policies": [{"action": "provider.use", "resource": "cat", "effect": "deny"}]
        });
        let summary = summarize_config(&doc);
        assert_eq!(summary.default_model, "demo/a");
        assert_eq!(summary.providers.len(), 2);
        let demo = &summary.providers[0];
        assert!(demo.enabled);
        assert!(!demo.catalog);
        assert_eq!(demo.models.len(), 2);
        assert_eq!(demo.models[0].context, Some(1000));
        assert_eq!(demo.models[0].tools, Some(true));
        assert_eq!(demo.models[0].variants[0].effort, "high");
        assert_eq!(demo.headers, vec![("H".to_string(), "1".to_string())]);
        let cat = &summary.providers[1];
        assert!(!cat.enabled);
        assert!(cat.catalog);
        assert_eq!(cat.denied_by, Some("provider"));
    }
}
