# Re-record from the project root: npm run build && vhs docs/images/demo.tape
# Dry run only: validates the sample plan, never starts an agent.
Output docs/images/demo.gif
Set Shell "bash"
Set FontSize 16
Set Width 1200
Set Height 400
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms

Hide
Type "alias orcha='node dist/index.js' && PS1='$ ' && clear" Enter
Sleep 1s
Show

Type "cat docs/images/demo-plan.md | head -20" Sleep 400ms Enter
Sleep 3s
Type "clear" Enter
Type "orcha run docs/images/demo-plan.md --dry-run" Sleep 400ms Enter
Sleep 4s
