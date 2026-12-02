//! What witt knows about particular terminals.

/// Whether to ask for Sixel pictures without being told to.
///
/// The image library under textual-rs refuses Sixel on Konsole, because
/// older Konsoles drew it badly, and falls back to half blocks. Konsole
/// 26.04 and newer draw it well, so there witt asks for it.
///
/// `konsole_version` is the `KONSOLE_VERSION` variable, such as
/// "260403" for 26.04.3. Inside tmux that variable can be left over from
/// another terminal, so there the choice is left to textual-rs. A
/// protocol the user chose themselves is never overridden.
pub fn konsole_wants_sixel(konsole_version: Option<&str>, in_tmux: bool, user_chose: bool) -> bool {
    if in_tmux || user_chose {
        return false;
    }
    konsole_version
        .and_then(|v| v.trim().parse::<u32>().ok())
        .is_some_and(|v| v >= 260_400)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_konsole_gets_sixel_without_being_asked() {
        assert!(konsole_wants_sixel(Some("260403"), false, false));
        assert!(konsole_wants_sixel(Some("260400"), false, false));
        assert!(konsole_wants_sixel(Some("270100"), false, false));
    }

    #[test]
    fn an_old_konsole_or_another_terminal_does_not() {
        assert!(!konsole_wants_sixel(Some("241200"), false, false));
        assert!(!konsole_wants_sixel(Some("260399"), false, false));
        assert!(!konsole_wants_sixel(None, false, false));
        assert!(!konsole_wants_sixel(Some(""), false, false));
        assert!(!konsole_wants_sixel(Some("nonsense"), false, false));
    }

    #[test]
    fn tmux_and_the_users_own_choice_are_left_alone() {
        // in tmux the variable may belong to a terminal no longer attached
        assert!(!konsole_wants_sixel(Some("260403"), true, false));
        assert!(!konsole_wants_sixel(Some("260403"), false, true));
    }
}
