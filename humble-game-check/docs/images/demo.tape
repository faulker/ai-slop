# Re-record from the project root: cargo build --release && vhs docs/images/demo.tape
# Uses the checked-in fixture dump, no network and no real accounts.
Output docs/images/demo.gif
Set Shell "bash"
Set FontSize 15
Set Width 1400
Set Height 330
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms

Hide
Type "export PATH=$PWD/target/release:$PATH && PS1='$ ' && clear" Enter
Sleep 1s
Show

Type "humble-game-check --from-dump tests/fixtures/dump" Sleep 400ms Enter
Sleep 4s
