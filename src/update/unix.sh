set -eu
while kill -0 "$RVX_PID" 2>/dev/null; do sleep 0.25; done
launch="$RVX_OLD"
restart() {
    status=$?
    rm -f "$RVX_SETUP" "$RVX_DIR/choices.plist"
    rmdir "$RVX_DIR" || true
    if [[ $status != 0 ]]; then
        if [[ $(uname) == Darwin ]]; then
            /usr/bin/osascript -e 'display alert "MewSynthVX update failed" message "Try installing from GitHub Releases."' || true
        else
            notify-send 'MewSynthVX update failed' 'Try installing from GitHub Releases.' || true
        fi
    fi
    if [[ -n $RVX_PROJECT ]]; then exec "$launch" "$RVX_PROJECT"; fi
    exec "$launch"
}
trap restart EXIT
if [[ $(uname) == Darwin ]]; then
    vst="$HOME/Library/Audio/Plug-Ins/VST3"
    selected=0
    if [[ -d "$vst/MewSynthVX Plugin.vst3" || -d "$vst/MewSynthVX ARA.vst3" ]]; then selected=1; fi
    cat > "$RVX_DIR/choices.plist" <<EOF
<plist version="1.0"><array><dict>
<key>choiceIdentifier</key><string>vst3</string>
<key>choiceAttribute</key><string>selected</string>
<key>attributeSetting</key><integer>$selected</integer>
</dict></array></plist>
EOF
    /usr/sbin/installer -pkg "$RVX_SETUP" -target CurrentUserHomeDirectory -applyChoiceChangesXML "$RVX_DIR/choices.plist"
    launch="$HOME/Applications/MewSynthVX.app/Contents/MacOS/MewSynthVX"
else
    /bin/bash "$RVX_SETUP" --update
    launch="$HOME/.local/lib/mewsynthvx/rynthvx"
fi
