# Builds a throwaway audiobook library with fake mp3 files. Source this, don't run it.
DEMO_DIR=$(mktemp -d)
for book in "Dune" "Neuromancer"; do
  mkdir -p "$DEMO_DIR/library/$book"
  for n in 1 2 3 10; do
    printf 'fake-audio-%s' "$n" > "$DEMO_DIR/library/$book/$n.mp3"
  done
done
export PATH="$PWD/target/release:$PATH"
cd "$DEMO_DIR"
