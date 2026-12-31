set -eu
while kill -0 "$MEWSYNTHVX_UPDATE_PID" 2>/dev/null; do sleep 0.25; done
launch="$MEWSYNTHVX_UPDATE_OLD"
restart() {
    status=$?
    rm -f "$MEWSYNTHVX_UPDATE_SETUP" "$MEWSYNTHVX_UPDATE_DIR/choices.plist"
    rmdir "$MEWSYNTHVX_UPDATE_DIR" || true
    if [[ $status != 0 ]]; then
        if [[ $(uname) == Darwin ]]; then
            /usr/bin/osascript -e 'display alert (system attribute "MEWSYNTHVX_UPDATE_FAILURE") message (system attribute "MEWSYNTHVX_UPDATE_HINT")' || true
        else
            notify-send "$MEWSYNTHVX_UPDATE_FAILURE" "$MEWSYNTHVX_UPDATE_HINT" || true
        fi
    fi
    if [[ -n $MEWSYNTHVX_UPDATE_PROJECT ]]; then exec "$launch" "$MEWSYNTHVX_UPDATE_PROJECT"; fi
    exec "$launch"
}
trap restart EXIT
if [[ $(uname) == Darwin ]]; then
    vst="$HOME/Library/Audio/Plug-Ins/VST3"
    selected=0
    if [[ -d "$vst/MewSynthVX Plugin.vst3" || -d "$vst/MewSynthVX ARA.vst3" ]]; then selected=1; fi
    cat > "$MEWSYNTHVX_UPDATE_DIR/choices.plist" <<EOF
<plist version="1.0"><array><dict>
<key>choiceIdentifier</key><string>vst3</string>
<key>choiceAttribute</key><string>selected</string>
<key>attributeSetting</key><integer>$selected</integer>
</dict></array></plist>
EOF
    /usr/sbin/installer -pkg "$MEWSYNTHVX_UPDATE_SETUP" -target CurrentUserHomeDirectory -applyChoiceChangesXML "$MEWSYNTHVX_UPDATE_DIR/choices.plist"
    launch="$HOME/Applications/MewSynthVX.app/Contents/MacOS/MewSynthVX"
else
    /bin/bash "$MEWSYNTHVX_UPDATE_SETUP" --update
    launch="$HOME/.local/lib/mewsynthvx/mewsynthvx"
fi
