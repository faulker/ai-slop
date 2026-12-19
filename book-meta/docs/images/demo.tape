# Re-record from the project root: cargo build --release && vhs docs/images/demo.tape
# Only shows --help output. Nothing touches the network or your books.
Output docs/images/demo.gif
Set Shell "bash"
Set FontSize 15
Set Width 1200
Set Height 560
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms

Hide
Type "source docs/images/demo-setup.sh && PS1='$ ' && clear" Enter
Sleep 1s
Show

Type "book-meta --help" Sleep 400ms Enter
Sleep 3s
Type "clear" Enter
Type "book-meta scan --help" Sleep 400ms Enter
Sleep 5s
