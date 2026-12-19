# Source from the project root: creates a throwaway git repo with fake changes and stashes.
D=$(mktemp -d)
export PATH="$PWD/target/release:$PATH"
cd "$D" && git init -q . && git config user.email demo@example.com && git config user.name Demo
printf 'fn main() {\n    println!("hello");\n}\n' > main.rs
printf '# Demo\n\nA sample project.\n' > README.md
printf 'name = "demo"\nversion = 1\n' > config.toml
git add . && git commit -qm init
printf 'fn main() {\n    println!("hello, world");\n    run();\n}\n' > main.rs
git stash -q -m "wip: greeting"
printf '# Demo\n\nA sample project.\n\nUsage: run it.\n' > README.md
git stash -q -m "docs: usage"
printf 'fn main() {\n    println!("v2");\n}\n' > main.rs
printf 'name = "demo"\nversion = 2\n' > config.toml
printf 'TODO\n' > notes.txt
