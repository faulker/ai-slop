# Re-record from the project root: cargo build --release && vhs docs/images/demo.tape
# Runs against a throwaway git repo (docs/images/demo-setup.sh), never your real repos.
Output docs/images/demo.gif
Set Shell "bash"
Set FontSize 16
Set Width 1200
Set Height 620
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms

Hide
Type "source docs/images/demo-setup.sh && PS1='$ ' && clear" Enter
Sleep 2s
Show

Type "stash-mgr" Sleep 400ms Enter
Sleep 2s
Down Sleep 500ms
Space Sleep 700ms
Down Sleep 500ms
Space Sleep 1s
Tab Sleep 2s
Down Sleep 1.5s
Type "j" Sleep 1s
Type "q" Sleep 1s
