//! Utilidades de texto: normalização, truncamento, formatação de números e datas,
//! e um hash SHA-256 simples para detectar conflito de edição.

use sha2::{Digest, Sha256};

pub fn sha256_hex(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Normaliza finais de linha para LF (usado só em comparações; nunca na gravação).
pub fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// Trunca uma string para caber em `max` caracteres, com reticências.
pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    if max <= 1 {
        return "…".to_string();
    }
    let mut out: String = text.chars().take(max - 1).collect();
    out.push('…');
    out
}

/// Encurta um caminho de arquivo para exibição, mantendo o final dele.
pub fn shorten_path(path: &str, max: usize) -> String {
    let chars: Vec<char> = path.chars().collect();
    if chars.len() <= max {
        return path.to_string();
    }
    if max <= 1 {
        return "…".to_string();
    }
    let keep = max - 1;
    let tail: String = chars[chars.len() - keep..].iter().collect();
    format!("…{tail}")
}

/// Nome amigável curto de um pacote do OpenCode.
pub fn short_package(package: &str) -> String {
    package
        .replace("@opencode/ai/providers/", "")
        .replace("openai-compatible/responses", "openai (Responses)")
        .replace("anthropic-compatible", "anthropic (Messages)")
}

/// "128k", "200k", "1M" a partir de tokens.
pub fn format_tokens(value: u64) -> String {
    if value >= 1_000_000 {
        let millions = value as f64 / 1_000_000.0;
        if (millions.fract()).abs() < 0.05 {
            format!("{millions:.0}M")
        } else {
            format!("{millions:.1}M")
        }
    } else if value >= 1_000 {
        let thousands = value as f64 / 1_000.0;
        if (thousands.fract()).abs() < 0.05 {
            format!("{thousands:.0}k")
        } else {
            format!("{thousands:.1}k")
        }
    } else {
        value.to_string()
    }
}

/// Tamanho em bytes legível (B / KB / MB).
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Data/hora local "dd/mm/aaaa hh:mm" a partir de `SystemTime` (UTC, sem dependência de fuso).
pub fn format_timestamp(seconds: i64) -> String {
    // Civil date from unix seconds (Howard Hinnant's algorithm), UTC.
    let days = seconds.div_euclid(86_400);
    let secs_of_day = seconds.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    format!("{d:02}/{m:02}/{year:04} {hour:02}:{minute:02}")
}

/// Carimbo para nomes de backup: `AAAAMMDD-HHMMSS` (UTC).
pub fn backup_stamp(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let secs_of_day = seconds.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    format!("{year:04}{m:02}{d:02}-{hour:02}{minute:02}{second:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_conhecido() {
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn tokens_e_bytes() {
        assert_eq!(format_tokens(128_000), "128k");
        assert_eq!(format_tokens(200_000), "200k");
        assert_eq!(format_tokens(1_000_000), "1M");
        assert_eq!(format_tokens(500), "500");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
    }

    #[test]
    fn data_civil() {
        assert_eq!(format_timestamp(0), "01/01/1970 00:00");
        assert_eq!(backup_stamp(0), "19700101-000000");
        // 2026-12-24 15:04:11 UTC
        let ts = 1_798_124_651;
        assert_eq!(format_timestamp(ts), "24/12/2026 15:04");
        assert_eq!(backup_stamp(ts), "20261224-150411");
    }

    #[test]
    fn pacote_curto_e_truncate() {
        assert_eq!(
            short_package("@opencode/ai/providers/anthropic-compatible"),
            "anthropic (Messages)"
        );
        assert_eq!(truncate("abcdef", 4), "abc…");
        assert_eq!(truncate("abc", 4), "abc");
        assert_eq!(shorten_path("C:/a/b/c.jsonc", 14), "C:/a/b/c.jsonc");
        assert_eq!(shorten_path("C:/a/b/c.jsonc", 13), "…/a/b/c.jsonc");
        assert_eq!(shorten_path("C:/a/b/c.jsonc", 8), "…c.jsonc");
    }
}
