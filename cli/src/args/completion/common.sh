# BorrowMap suggestions are static. Tab never loads the project or runs Cargo.
# Both shell adapters supply only the words before the cursor after borrowmap.
_borrowmap_candidates() {
    local word mode='' value='' matrix='' undo_opts='@undo@' with_id=''
    local clean_all='--all' clean_preview='--dry-run' clean_forget=''
    local common='@general@'
    local selection='@selection@'
    local output='@output@'
    for word in "$@"; do
        if [[ -n $value ]]; then
            [[ $word == '=' ]] || value=''
            continue
        fi
        case "$word" in
            --) mode=cargo ;;
            @arguments@) value=$word ;;
            --matrix) matrix='@matrix@' ;;
            --dry-run) undo_opts='--report'; clean_preview=''; clean_forget='' ;;
            --forget) undo_opts='--report' ;;
            --all) clean_all=''; if [[ -n $clean_preview ]]; then clean_forget='--forget-undo'; fi ;;
            --forget-undo) clean_forget=''; clean_preview='' ;;
            @commands@) [[ -n $mode ]] || mode=$word ;;
            [0-9]*|r[0-9]*) with_id=1 ;;
        esac
    done
    case "$value" in
        --manifest-path) _bm_files=1 ;;
        --test-scope) _bm_choices='@scopes@' ;;
        --format) _bm_choices='short' ;;
        '') case "$mode" in
            help) _bm_choices='@topics@' ;;
            completions) _bm_choices='zsh bash --help' ;;
            undo) _bm_choices="$common $undo_opts" ;;
            apply) _bm_choices="$common @apply@" ;;
            show|diff)
                if [[ -n $with_id ]]; then _bm_choices="$common --report"
                else _bm_choices="$common @show@"
                fi ;;
            cache) _bm_choices="status $common" ;;
            clean) _bm_choices="$clean_all $clean_preview $clean_forget $common" ;;
            report) _bm_choices="$common @report@" ;;
            cargo) _bm_choices="$selection --manifest-path --tests --release --profile" ;;
            audit) _bm_choices="$common @audit@ $matrix $output $selection --" ;;
            check) _bm_choices="$common $output $selection --" ;;
            *) _bm_choices="@list@ $common $output $selection --" ;;
        esac ;;
    esac
}
