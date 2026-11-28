//! kbl — troca de layout de teclado para i3wm, com feedback (notificação e LED).
//!
//! Config opcional em `~/.config/kbl/config`:
//!
//! ```text
//! # um layout por linha: layout <nome> [variante] [as <rótulo>] [color <#hex>]
//! layout br abnt2 as PT color #7aa2f7
//! layout us intl  as EN color #e0af68
//! # feedback (on/off)
//! notify = on
//! led    = off   # pisca o Scroll Lock: 1 piscada = 1º layout, 2 = 2º...
//! ```

use std::env;
use std::fmt;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

#[derive(Clone, Debug)]
struct Layout {
    name: String,
    variant: String,
    /// Rótulo amigável (`as EN`); vazio = usa o padrão (US-intl).
    label: String,
    /// Cor hex para a Polybar (`color #e0af68`); vazio = cor padrão do módulo.
    color: String,
}

impl PartialEq for Layout {
    // identidade = layout + variante; rótulo e cor são só apresentação
    fn eq(&self, o: &Self) -> bool {
        self.name == o.name && self.variant == o.variant
    }
}

impl Layout {
    fn new(name: &str, variant: &str) -> Self {
        Self { name: name.into(), variant: variant.into(), label: String::new(), color: String::new() }
    }

    /// Versão curta: rótulo, ou só o nome do layout em maiúsculas.
    fn short(&self) -> String {
        if self.label.is_empty() { self.name.to_uppercase() } else { self.label.clone() }
    }

    /// Texto com tags de formatação da Polybar (`%{F#cor}…%{F-}`).
    fn polybar(&self, short: bool) -> String {
        let text = if short { self.short() } else { self.to_string() };
        if self.color.is_empty() { text } else { format!("%{{F{}}}{text}%{{F-}}", self.color) }
    }
}

impl fmt::Display for Layout {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if !self.label.is_empty() {
            write!(f, "{}", self.label)
        } else if self.variant.is_empty() {
            write!(f, "{}", self.name.to_uppercase())
        } else {
            write!(f, "{}-{}", self.name.to_uppercase(), self.variant)
        }
    }
}

struct Config {
    layouts: Vec<Layout>,
    notify: bool,
    led: bool,
}

impl Config {
    fn default_layouts() -> Vec<Layout> {
        vec![Layout::new("br", "abnt2"), Layout::new("us", "intl")]
    }

    fn load() -> Self {
        let path = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|p| p.join("kbl/config"));
        match path.and_then(|p| fs::read_to_string(p).ok()) {
            Some(text) => Self::parse(&text),
            None => Self::parse(""),
        }
    }

    fn parse(text: &str) -> Self {
        let mut cfg = Config { layouts: vec![], notify: true, led: false };
        for line in text.lines() {
            let line = strip_comment(line).trim();
            let mut words = line.split_whitespace();
            if words.next() == Some("layout") {
                if let Some(name) = words.next() {
                    cfg.layouts.push(parse_layout(name, words));
                }
            } else if let Some((k, v)) = line.split_once('=') {
                let on = matches!(v.trim(), "on" | "true" | "1" | "yes");
                match k.trim() {
                    "notify" => cfg.notify = on,
                    "led" => cfg.led = on,
                    _ => {}
                }
            }
        }
        if cfg.layouts.is_empty() {
            cfg.layouts = Self::default_layouts();
        }
        cfg
    }
}

/// Remove comentário: um `#` seguido de espaço (ou fim de linha). `#7aa2f7` é cor, não comentário.
fn strip_comment(line: &str) -> &str {
    let b = line.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        if c == b'#' && (i == 0 || b[i - 1].is_ascii_whitespace()) && b.get(i + 1).is_none_or(|n| n.is_ascii_whitespace()) {
            return &line[..i];
        }
    }
    line
}

/// Lê o resto de uma linha `layout`: `[variante] [as <rótulo>] [color <#hex>]`.
fn parse_layout<'a>(name: &str, mut words: impl Iterator<Item = &'a str>) -> Layout {
    let mut l = Layout::new(name, "");
    let mut first = true;
    while let Some(w) = words.next() {
        match w {
            "as" => l.label = words.next().unwrap_or("").to_string(),
            "color" => l.color = words.next().unwrap_or("").to_string(),
            v if first => l.variant = v.to_string(),
            _ => {}
        }
        first = false;
    }
    l
}

fn current() -> Result<Layout, String> {
    let out = Command::new("setxkbmap")
        .arg("-query")
        .output()
        .map_err(|e| format!("não consegui executar setxkbmap: {e}"))?;
    if !out.status.success() {
        return Err("setxkbmap -query falhou (X11 ativo? DISPLAY definido?)".into());
    }
    Ok(parse_query(&String::from_utf8_lossy(&out.stdout)))
}

fn parse_query(text: &str) -> Layout {
    let (mut name, mut variant) = (String::new(), String::new());
    for line in text.lines() {
        if let Some((k, v)) = line.split_once(':') {
            // "layout: br,us" -> considera só o primeiro (o ativo)
            let v = v.trim().split(',').next().unwrap_or("").to_string();
            match k.trim() {
                "layout" => name = v,
                "variant" => variant = v,
                _ => {}
            }
        }
    }
    Layout::new(&name, &variant)
}

fn apply(l: &Layout) -> Result<(), String> {
    let mut cmd = Command::new("setxkbmap");
    cmd.args(["-layout", &l.name]);
    // "-variant ''" limpa a variante anterior em vez de herdá-la
    cmd.args(["-variant", &l.variant]);
    let st = cmd.status().map_err(|e| format!("falha ao executar setxkbmap: {e}"))?;
    if st.success() { Ok(()) } else { Err(format!("setxkbmap recusou o layout {l}")) }
}

/// Executa um comando em segundo plano, sem esperar nem herdar stdio.
fn spawn_detached(prog: &str, args: &[&str]) {
    let _ = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Pede ao Polybar para reler o módulo `teclado` (custom/ipc, hook-0) na hora.
fn refresh_bar() {
    // timeout: se a Polybar estiver travada, não deixa processos pendurados
    spawn_detached("timeout", &["2", "polybar-msg", "action", "#teclado.hook.0"]);
}

fn feedback(cfg: &Config, l: &Layout, idx: usize) {
    if cfg.notify {
        spawn_detached(
            "notify-send",
            &[
                "-t", "1200",
                "-u", "low",
                "-a", "kbl",
                "-i", "input-keyboard",
                // substitui a notificação anterior em vez de empilhar (dunst / padrão)
                "-h", "string:x-dunst-stack-tag:kbl",
                "-h", "string:x-canonical-private-synchronous:kbl",
                "⌨  Layout de teclado",
                &l.to_string(),
            ],
        );
    }
    if cfg.led {
        // N piscadas do Scroll Lock = posição do layout (1-based)
        let blinks = (idx + 1).to_string();
        let script = format!(
            "for i in $(seq {blinks}); do xset led named 'Scroll Lock'; sleep 0.12; \
             xset -led named 'Scroll Lock'; sleep 0.12; done"
        );
        spawn_detached("sh", &["-c", &script]);
    }
}

fn position(cfg: &Config, cur: &Layout) -> Option<usize> {
    cfg.layouts
        .iter()
        .position(|l| l == cur)
        .or_else(|| cfg.layouts.iter().position(|l| l.name == cur.name))
}

fn switch(cfg: &Config, target: usize, quiet: bool) -> Result<(), String> {
    let l = &cfg.layouts[target];
    apply(l)?;
    println!("{l}");
    refresh_bar();
    if !quiet {
        feedback(cfg, l, target);
    }
    Ok(())
}

const HELP: &str = "\
kbl — troca de layout de teclado com feedback

uso:
  kbl [--short] [--polybar]  mostra o layout atual (--polybar: com a cor da config)
  kbl next | prev         avança/volta na lista de layouts
  kbl set <layout> [var]  define um layout específico (ex: kbl set us intl)
  kbl list                lista os layouts configurados (* = atual)
  kbl -q <comando>        executa sem notificação/LED

config: ~/.config/kbl/config (veja o topo de src/main.rs)";

fn run() -> Result<(), String> {
    let mut args: Vec<String> = env::args().skip(1).collect();
    let quiet = args.iter().any(|a| a == "-q" || a == "--quiet");
    args.retain(|a| a != "-q" && a != "--quiet");

    let cfg = Config::load();
    let cur = current()?;
    // usa a entrada da config (com rótulo/cor) quando o layout atual é conhecido
    let cur = position(&cfg, &cur).map(|i| cfg.layouts[i].clone()).unwrap_or(cur);
    let n = cfg.layouts.len();

    match args.first().map(String::as_str) {
        Some("next") => {
            let i = position(&cfg, &cur).map(|i| (i + 1) % n).unwrap_or(0);
            switch(&cfg, i, quiet)
        }
        Some("prev") => {
            let i = position(&cfg, &cur).map(|i| (i + n - 1) % n).unwrap_or(0);
            switch(&cfg, i, quiet)
        }
        Some("set") => {
            let name = args.get(1).ok_or("uso: kbl set <layout> [variante]")?;
            let l = Layout::new(name, args.get(2).map(String::as_str).unwrap_or(""));
            let l = position(&cfg, &l)
                .filter(|&i| cfg.layouts[i] == l)
                .map(|i| cfg.layouts[i].clone())
                .unwrap_or(l);
            apply(&l)?;
            println!("{l}");
            refresh_bar();
            if !quiet {
                let idx = cfg.layouts.iter().position(|x| *x == l).unwrap_or(0);
                feedback(&cfg, &l, idx);
            }
            Ok(())
        }
        Some("list") => {
            let at = position(&cfg, &cur);
            for (i, l) in cfg.layouts.iter().enumerate() {
                println!("{} {l}", if Some(i) == at { "*" } else { " " });
            }
            Ok(())
        }
        Some("-h") | Some("--help") | Some("help") => {
            println!("{HELP}");
            Ok(())
        }
        None | Some("status") | Some("--short") | Some("--polybar") => {
            let short = args.iter().any(|a| a == "--short");
            if args.iter().any(|a| a == "--polybar") {
                println!("{}", cur.polybar(short));
            } else if short {
                println!("{}", cur.short());
            } else {
                println!("{cur}");
            }
            Ok(())
        }
        Some(other) => Err(format!("comando desconhecido: {other}\n\n{HELP}")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("kbl: {e}");
            // erro também precisa ser percebido, não só impresso num terminal invisível
            spawn_detached("notify-send", &["-u", "critical", "-a", "kbl", "kbl: erro", &e]);
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_padrao_sem_arquivo() {
        let c = Config::parse("");
        assert_eq!(c.layouts, Config::default_layouts());
        assert!(c.notify && !c.led);
    }

    #[test]
    fn config_le_layouts_flags_e_comentarios() {
        let c = Config::parse("# oi\nlayout us\nlayout br abnt2 # trailing\nnotify = off\nled = on\n");
        assert_eq!(c.layouts, vec![Layout::new("us", ""), Layout::new("br", "abnt2")]);
        assert!(!c.notify && c.led);
    }

    #[test]
    fn config_ignora_palavras_parecidas() {
        let c = Config::parse("layouts br\n");
        assert_eq!(c.layouts, Config::default_layouts());
    }

    #[test]
    fn query_usa_primeiro_layout() {
        let l = parse_query("rules: evdev\nlayout: br,us\nvariant: abnt2,intl\n");
        assert_eq!(l, Layout::new("br", "abnt2"));
    }

    #[test]
    fn query_sem_variante() {
        assert_eq!(parse_query("layout:     us\n"), Layout::new("us", ""));
    }

    #[test]
    fn display_formata() {
        assert_eq!(Layout::new("br", "abnt2").to_string(), "BR-abnt2");
        assert_eq!(Layout::new("us", "").to_string(), "US");
    }

    #[test]
    fn posicao_cai_para_o_mesmo_nome() {
        let cfg = Config::parse("layout br abnt2\nlayout us intl\n");
        assert_eq!(position(&cfg, &Layout::new("us", "intl")), Some(1));
        assert_eq!(position(&cfg, &Layout::new("us", "dvorak")), Some(1));
        assert_eq!(position(&cfg, &Layout::new("de", "")), None);
    }

    #[test]
    fn cor_hex_nao_e_comentario() {
        assert_eq!(strip_comment("layout us color #fff # nota"), "layout us color #fff ");
        assert_eq!(strip_comment("# só comentário"), "");
        assert_eq!(strip_comment("a #b"), "a #b");
    }

    #[test]
    fn config_rotulo_e_cor() {
        let c = Config::parse("layout br abnt2 as PT color #7aa2f7\nlayout us as EN\nlayout de color #fff\n");
        assert_eq!(c.layouts[0].label, "PT");
        assert_eq!(c.layouts[0].color, "#7aa2f7");
        assert_eq!(c.layouts[0].variant, "abnt2");
        assert_eq!(c.layouts[1].variant, "");
        assert_eq!(c.layouts[1].label, "EN");
        assert_eq!(c.layouts[2].variant, "");
        assert_eq!(c.layouts[2].color, "#fff");
    }

    #[test]
    fn rotulo_nao_muda_identidade() {
        let c = Config::parse("layout br abnt2 as PT\n");
        assert_eq!(c.layouts[0], Layout::new("br", "abnt2"));
        assert_eq!(c.layouts[0].to_string(), "PT");
        assert_eq!(c.layouts[0].short(), "PT");
    }

    #[test]
    fn saida_polybar_com_cor() {
        let c = Config::parse("layout us intl as EN color #e0af68\nlayout br abnt2\n");
        assert_eq!(c.layouts[0].polybar(false), "%{F#e0af68}EN%{F-}");
        assert_eq!(c.layouts[1].polybar(true), "BR");
    }
}
