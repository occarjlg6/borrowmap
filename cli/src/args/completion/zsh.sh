# Load after shell frameworks and any existing Cargo completion.
if (( ! $+functions[compdef] )); then
    autoload -Uz compinit
    compinit
fi
if [[ ${_comps[cargo]-} != _borrowmap_cargo ]]; then
    typeset -g _borrowmap_previous_cargo=${_comps[cargo]-}
fi
_borrowmap_zsh() {
    local _bm_choices='' _bm_files='' prefix_arg=''
    if [[ $PREFIX == --*=* ]]; then
        prefix_arg=${PREFIX%%=*}
        compset -P '*='
        set -- "$@" "$prefix_arg"
    fi
    _borrowmap_candidates "$@"
    if [[ -n $_bm_files ]]; then
        _files
    elif [[ -n $_bm_choices ]]; then
        compadd -- ${=_bm_choices}
    fi
}
_borrowmap_cargo() {
    local i=2
    [[ ${words[2]-} == +* ]] && i=3
    if (( CURRENT > i )) && [[ ${words[i]} == borrowmap ]]; then
        _borrowmap_zsh "${(@)words[i+1,CURRENT-1]}"
    elif [[ -n ${_borrowmap_previous_cargo-} ]]; then
        "$_borrowmap_previous_cargo" "$@"
    elif (( CURRENT == i )) && [[ $PREFIX == bor* ]]; then
        compadd -- borrowmap
    else
        _default
    fi
}
_cargo-borrowmap() { _borrowmap_zsh "${(@)words[2,CURRENT-1]}"; }
compdef _borrowmap_cargo cargo
compdef _cargo-borrowmap cargo-borrowmap
