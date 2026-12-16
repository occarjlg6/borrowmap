# BorrowMap suggestions are static. Tab never loads the project or runs Cargo.
# The shell adapter provides the words before the cursor, after "borrowmap".
_borrowmap_candidates() {
    local word mode='' value='' undo_opts='--dry-run --forget'
    local common='--help -h --manifest-path'
    local selection='--package -p --workspace --exclude --all-targets --target --features -F --all-features --no-default-features --offline --locked --frozen'
    local output='--open --html --json --summary --format --profile --verify-tests --test-scope --test-timeout --unit-only --version -V'
    for word in "$@"; do
        if [[ -n $value ]]; then
            [[ $word == '=' ]] || value=''
            continue
        fi
        case "$word" in
            --) mode=cargo ;;
            --manifest-path|--report|--format|--test-scope|--test-timeout|--profile|--diff|--target|--features|-F|--package|-p|--exclude) value=$word ;;
            --dry-run) undo_opts='--dry-run' ;;
            --forget) undo_opts='--forget' ;;
            check|audit|show|diff|apply|undo|help|completions) [[ -n $mode ]] || mode=$word ;;
        esac
    done
    case "$value" in
        --manifest-path) _bm_files=1 ;;
        --test-scope) _bm_choices='selected affected workspace' ;;
        --format) _bm_choices='short' ;;
        '') case "$mode" in
            help) _bm_choices='check show diff apply undo audit tests profiles completions' ;;
            completions) _bm_choices='zsh bash --help' ;;
            undo) _bm_choices="$common --report $undo_opts" ;;
            apply) _bm_choices="$common --report --dry-run" ;;
            show|diff) _bm_choices="$common --report" ;;
            cargo) _bm_choices="$selection --manifest-path --tests --lib --bins --bin --examples --example --test --bench --benches --release --profile" ;;
            audit) _bm_choices="$common --diff --public $output $selection --" ;;
            check) _bm_choices="$common $output $selection --" ;;
            *) _bm_choices="check show diff apply undo audit help completions $common $output $selection --" ;;
        esac ;;
    esac
}
