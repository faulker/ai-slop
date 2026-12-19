# Re-record from the project root: cargo build --release && vhs docs/images/demo.tape
# Uses fake files in a temp dir (docs/images/demo-setup.sh), never your real audio.
Output docs/images/demo.gif
Set Shell "bash"
Set FontSize 16
Set Width 1100
Set Height 480
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms

Hide
Type "source docs/images/demo-setup.sh && PS1='$ ' && clear" Enter
Sleep 1s
Show

Type "AudioMerge --source library --dry-run" Sleep 400ms Enter
Sleep 3s
Type "AudioMerge --source library --output merged" Sleep 400ms Enter
Sleep 2s
Type "ls merged" Sleep 400ms Enter
Sleep 3s
