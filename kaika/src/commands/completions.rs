//! `kaika completions <zsh|bash|fish>`: print shell completion scripts with zero extra dependencies.

use super::{Ctx, KErr, KResult};
use crate::config;

const COMMANDS: &[(&str, &str)] = &[
    ("install", "Install packages (name, source:name, or URL)"),
    ("uninstall", "Remove packages"),
    ("remove", "Remove packages (alias for uninstall)"),
    ("upgrade", "Upgrade named packages or --all"),
    ("reinstall", "Reinstall managed packages"),
    ("restart", "Quit and reopen running apps"),
    ("update", "Refresh package indexes"),
    ("list", "List everything installed"),
    (
        "status",
        "Show installed counts, updates, and waiting items",
    ),
    ("adopt", "Adopt packages installed without kaika"),
    (
        "unadopt",
        "Remove entries from manifest without uninstalling",
    ),
    ("hide", "Hide items from list and status"),
    ("unhide", "Show hidden items again"),
    ("pin", "Pin items at their current version"),
    ("unpin", "Allow updates for pinned items"),
    ("block", "Block items from being installed or upgraded"),
    ("unblock", "Lift a block"),
    ("search", "Search every backend and recipes"),
    ("info", "Show details for a package"),
    ("outdated", "Show packages with newer versions available"),
    ("recipe", "List, show, or remove recipes"),
    ("export", "Export managed packages and rules as TOML"),
    ("sync", "Install missing packages from an export snapshot"),
    ("doctor", "Check backends, state, and decision layer"),
    ("cleanup", "Remove old downloads and caches"),
    ("schedule", "Manage daily update check and watcher"),
    ("setup", "Install missing tools and configure Gemini key"),
    ("config", "Show or change configuration"),
    ("completions", "Print shell completions"),
];

pub(super) fn completions(_ctx: &Ctx, shell: &str) -> KResult {
    match shell {
        "zsh" => print!("{}", zsh()),
        "bash" => print!("{}", bash()),
        "fish" => print!("{}", fish()),
        other => return Err(KErr::usage(format!("unsupported shell '{other}'"))),
    }
    Ok(())
}

fn zsh() -> String {
    let mut cmds = String::new();
    for (name, desc) in COMMANDS {
        cmds.push_str(&format!("        '{name}:{desc}'\n"));
    }
    let cfg_keys = config::key_names().join(" ");
    format!(
        r#"#compdef kaika

_kaika() {{
    local -a commands
    commands=(
{cmds}    )

    _arguments -C \
        '(-q --quiet)'{{-q,--quiet}}'[Print less]' \
        '(-v --verbose)'{{-v,--verbose}}'[Print more]' \
        '--json[Machine-readable output]' \
        '1:command:->cmd' \
        '*::arg:->args'

    case "$state" in
        cmd)
            _describe -t commands 'kaika command' commands
            ;;
        args)
            case "$words[1]" in
                install|reinstall|sync)
                    _arguments '(-n --dry-run)'{{-n,--dry-run}}'[Print plan only]' '(-y --yes)'{{-y,--yes}}'[Skip confirmation]' '(-f --force)'{{-f,--force}}'[Override safety]' '*:package:'
                    ;;
                uninstall|remove)
                    _arguments '--zap[Also remove support files]' '(-n --dry-run)'{{-n,--dry-run}}'[Print plan only]' '(-y --yes)'{{-y,--yes}}'[Skip confirmation]' '(-f --force)'{{-f,--force}}'[Override safety]' '*:package:'
                    ;;
                upgrade|restart|adopt)
                    _arguments '--all[Apply to all]' '(-n --dry-run)'{{-n,--dry-run}}'[Print plan only]' '(-y --yes)'{{-y,--yes}}'[Skip confirmation]' '(-f --force)'{{-f,--force}}'[Override safety]' '*:package:'
                    ;;
                list)
                    _arguments '--all[Open every group]' '--fresh[Scan live]' '*:group:'
                    ;;
                status)
                    _arguments '--fresh[Check live]'
                    ;;
                outdated)
                    _arguments '--notify[Post macOS notification]' '--fresh[Check live]'
                    ;;
                doctor)
                    _arguments '--fix[Clean stale locks/caches and reload watcher]'
                    ;;
                cleanup)
                    _arguments '(-n --dry-run)'{{-n,--dry-run}}'[Dry run]'
                    ;;
                schedule)
                    _arguments '1:action:(on off status)' '--at[Time of day (HH:MM)]:time:' '(-n --dry-run)'{{-n,--dry-run}}'[Dry run]'
                    ;;
                recipe)
                    _arguments '1:subcommand:(list show rm)' '*:recipe:'
                    ;;
                export)
                    _arguments '(-o --output)'{{-o,--output}}'[Write to file]:file:_files'
                    ;;
                config)
                    _arguments '1:action:(get set unset reset path edit)' '2:key:({cfg_keys})'
                    ;;
                completions)
                    _arguments '1:shell:(zsh bash fish)'
                    ;;
            esac
            ;;
    esac
}}

_kaika "$@"
"#
    )
}

fn bash() -> String {
    let names: Vec<&str> = COMMANDS.iter().map(|(n, _)| *n).collect();
    let list = names.join(" ");
    let cfg_keys = config::key_names().join(" ");
    format!(
        r#"_kaika_completions() {{
    local cur prev cmd
    cur="${{COMP_WORDS[COMP_CWORD]}}"
    prev="${{COMP_WORDS[COMP_CWORD-1]}}"
    cmd="${{COMP_WORDS[1]}}"

    if [[ $COMP_CWORD -eq 1 ]]; then
        COMPREPLY=( $(compgen -W "{list}" -- "$cur") )
        return 0
    fi

    case "$cmd" in
        schedule)
            COMPREPLY=( $(compgen -W "on off status --at --dry-run" -- "$cur") )
            ;;
        recipe)
            COMPREPLY=( $(compgen -W "list show rm" -- "$cur") )
            ;;
        config)
            if [[ $COMP_CWORD -eq 2 ]]; then
                COMPREPLY=( $(compgen -W "get set unset reset path edit" -- "$cur") )
            else
                COMPREPLY=( $(compgen -W "{cfg_keys}" -- "$cur") )
            fi
            ;;
        completions)
            COMPREPLY=( $(compgen -W "zsh bash fish" -- "$cur") )
            ;;
        list)
            COMPREPLY=( $(compgen -W "--all --fresh --json --quiet" -- "$cur") )
            ;;
        status)
            COMPREPLY=( $(compgen -W "--fresh --json --quiet" -- "$cur") )
            ;;
        outdated)
            COMPREPLY=( $(compgen -W "--notify --fresh --json" -- "$cur") )
            ;;
        doctor)
            COMPREPLY=( $(compgen -W "--fix --json --quiet" -- "$cur") )
            ;;
        uninstall|remove)
            COMPREPLY=( $(compgen -W "--zap --dry-run --yes --force --json" -- "$cur") )
            ;;
        upgrade|restart|adopt)
            COMPREPLY=( $(compgen -W "--all --dry-run --yes --force --json" -- "$cur") )
            ;;
        install|reinstall|sync)
            COMPREPLY=( $(compgen -W "--dry-run --yes --force --json" -- "$cur") )
            ;;
    esac
}}

complete -F _kaika_completions kaika
"#
    )
}

fn fish() -> String {
    let mut out = String::from("# Fish completions for kaika\n");
    out.push_str("complete -c kaika -s q -l quiet -d 'Print less'\n");
    out.push_str("complete -c kaika -s v -l verbose -d 'Print more'\n");
    out.push_str("complete -c kaika -l json -d 'Machine-readable output'\n");
    for (name, desc) in COMMANDS {
        out.push_str(&format!(
            "complete -c kaika -n '__fish_use_subcommand' -a '{name}' -d '{desc}'\n"
        ));
    }
    out.push_str(
        "complete -c kaika -n '__fish_seen_subcommand_from list' -l all -d 'Open every group'\n",
    );
    out.push_str("complete -c kaika -n '__fish_seen_subcommand_from list status outdated' -l fresh -d 'Bypass saved cache'\n");
    out.push_str("complete -c kaika -n '__fish_seen_subcommand_from outdated' -l notify -d 'Post macOS notification'\n");
    out.push_str("complete -c kaika -n '__fish_seen_subcommand_from doctor' -l fix -d 'Clean stale locks/caches and reload watcher'\n");
    out.push_str("complete -c kaika -n '__fish_seen_subcommand_from uninstall remove' -l zap -d 'Remove support files'\n");
    out.push_str("complete -c kaika -n '__fish_seen_subcommand_from upgrade restart adopt' -l all -d 'All items'\n");
    out.push_str(
        "complete -c kaika -n '__fish_seen_subcommand_from schedule' -a 'on off status'\n",
    );
    out.push_str("complete -c kaika -n '__fish_seen_subcommand_from recipe' -a 'list show rm'\n");
    out.push_str(
        "complete -c kaika -n '__fish_seen_subcommand_from config' -a 'get set unset reset path edit'\n",
    );
    let cfg_keys = config::key_names().join(" ");
    out.push_str(&format!(
        "complete -c kaika -n '__fish_seen_subcommand_from config; and __fish_seen_subcommand_from get set unset' -a '{cfg_keys}'\n"
    ));
    out.push_str(
        "complete -c kaika -n '__fish_seen_subcommand_from completions' -a 'zsh bash fish'\n",
    );
    out
}
