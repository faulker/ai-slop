# Re-record from the project root: vhs docs/images/demo.tape
# Uses fake usage history (docs/images/demo-history.py), never your real data.
Output docs/images/demo.gif
Set Shell "bash"
Set FontSize 18
Set Width 900
Set Height 360
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms

Hide
Type "python3 -I docs/images/demo-history.py /tmp/cu-demo.json && export CLAUDE_USAGE_HISTORY_FILE=/tmp/cu-demo.json PATH=$PWD/target/release:$PATH PS1='$ ' && clear" Enter
Sleep 500ms
Show

Type "claude-usage" Sleep 400ms Enter
Sleep 2.5s
Type "claude-usage --source local --format json | jq '.five_hour'" Sleep 400ms Enter
Sleep 3.5s
