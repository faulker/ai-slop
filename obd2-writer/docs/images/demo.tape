# Re-record from the project root: cargo build --release && vhs docs/images/demo.tape
# Offline only: shows -h, never touches the adapter or a vehicle.
Output docs/images/demo.gif
Set Shell "bash"
Set FontSize 15
Set Width 1500
Set Height 760
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms

Hide
Type "export PATH=$PWD/target/release:$PATH && PS1='$ ' && clear" Enter
Sleep 1s
Show

Type "obd2-writer -h" Sleep 400ms Enter
Sleep 5s
