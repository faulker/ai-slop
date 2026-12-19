# Re-record from the project root: cargo build --release && vhs docs/images/demo.tape
# Shows only --help, so nothing about the host machine is captured.
Output docs/images/demo.gif
Set Shell "bash"
Set FontSize 16
Set Width 1100
Set Height 340
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms

Hide
Type "alias ai-hardware-eval=./target/release/ai-hardware-eval && PS1='$ ' && clear" Enter
Sleep 1s
Show

Type "ai-hardware-eval --help" Sleep 400ms Enter
Sleep 5s
