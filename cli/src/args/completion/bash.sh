# Preserve a pre-existing function (including bash-completion's lazy loader).
_borrowmap_setup() {
    local spec
    if ! complete -p cargo >/dev/null 2>&1 && declare -F _completion_loader >/dev/null; then
        _completion_loader cargo || :
    fi
    spec=$(complete -p cargo 2>/dev/null) || spec=''
    case "$spec" in
        *' -F _borrowmap_bash '*) return ;;
        *' -F '*)
            _borrowmap_previous_cargo=${spec#* -F }
            _borrowmap_previous_cargo=${_borrowmap_previous_cargo%% *} ;;
        '') _borrowmap_previous_cargo='' ;;
        *) printf '%s\n' 'BorrowMap kept a custom Cargo completion. Use cargo-borrowmap directly.' >&2
           return ;;
    esac
    complete -o default -F _borrowmap_bash cargo
}
_borrowmap_bash() {
    local start=1 cur=${COMP_WORDS[COMP_CWORD]} _bm_choices='' _bm_files='' prefix='' item
    if [[ ${COMP_WORDS[0]##*/} == cargo ]]; then
        [[ ${COMP_WORDS[1]-} == +* ]] && start=2
        if (( COMP_CWORD <= start )) || [[ ${COMP_WORDS[start]} != borrowmap ]]; then
            if [[ -n ${_borrowmap_previous_cargo-} ]]; then
                "$_borrowmap_previous_cargo" "$@"
            elif (( COMP_CWORD == start )) && [[ $cur == bor* ]]; then
                COMPREPLY=(borrowmap)
            fi
            return
        fi
        ((start++))
    fi
    COMPREPLY=()
    set -- "${COMP_WORDS[@]:start:COMP_CWORD-start}"
    if [[ $cur == --*=* ]]; then
        prefix=${cur%%=*}=
        set -- "$@" "${prefix%=}"
        cur=${cur#*=}
    elif [[ $cur == '=' ]]; then
        cur=''
    fi
    _borrowmap_candidates "$@"
    if [[ -n $_bm_files ]]; then
        # The default readline completer quotes paths, including spaces.
        return 0
    fi
    for item in $_bm_choices; do
        if [[ $item == "$cur"* ]]; then COMPREPLY+=("$prefix$item"); fi
    done
}
complete -o default -F _borrowmap_bash cargo-borrowmap
_borrowmap_setup
unset -f _borrowmap_setup
