# Re-record from the project root: cargo build --release && vhs docs/images/demo.tape
# Uses harmless echo/sleep jobs on a separate tmux socket ("mr-demo"), never your own tmux.
Output docs/images/demo.gif
Set Shell "bash"
Set FontSize 15
Set Width 1200
Set Height 500
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms

Hide
Type "alias multi-run-demo=$PWD/docs/images/demo-jobs.sh && cd $(mktemp -d) && PS1='$ ' && clear" Enter
Sleep 1s
Show

Type "multi-run-demo" Sleep 400ms Enter
Sleep 6s
Type "v" Sleep 3s
Type "j" Sleep 2s
Type "?" Sleep 3s
Type "?" Sleep 1s
Type "q" Sleep 1s
Type "k" Sleep 2s
Hide
Type "tmux -L mr-demo kill-server; clear" Enter
Sleep 2s
