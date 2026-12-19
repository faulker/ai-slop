# Re-record from the project root: cargo build --release && vhs docs/images/demo.tape
# Uses fake bookmarks and a local server (docs/images/demo-setup.sh).
Output docs/images/demo.gif
Set Shell "bash"
Set FontSize 16
Set Width 1200
Set Height 520
Set Padding 20
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms

Hide
Type "ROOT=$PWD; source docs/images/demo-setup.sh && PS1='$ ' && clear" Enter
Sleep 2s
Show

Type "bookmark-cleaner -i bookmarks.html -o cleaned.html --retries 0" Sleep 400ms Enter
Sleep 9s
Down Sleep 800ms
Space Sleep 1s
Down Sleep 800ms
Space Sleep 1s
Enter Sleep 2s
Type "q" Sleep 1s
