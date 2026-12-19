# Re-record from the project root: cargo build -p tracker-cli && vhs docs/images/demo.tape
# Offline only: shows the CLI help, no board or network is touched.
Output docs/images/demo.gif
Set Shell "bash"
Set FontSize 15
Set Width 1200
Set Height 430
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms

Hide
Type "export PATH=$PWD/target/debug:$PATH && PS1='$ ' && clear" Enter
Sleep 1s
Show

Type "lora-tracker --help" Sleep 400ms Enter
Sleep 5s
