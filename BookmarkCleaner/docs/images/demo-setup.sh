# Sourced by demo.tape. Builds fake bookmarks and a local server; touches nothing real.
D=$(mktemp -d); cd "$D"; mkdir www
for n in docs blog tools; do echo ok > www/$n.html; done
(cd www && python3 -m http.server 8765 >/dev/null 2>&1 &)
sleep 1
{
echo '<!DOCTYPE NETSCAPE-Bookmark-file-1><DL><p>'
for n in docs blog tools gone-1 old-page missing-post retired; do echo "<DT><A HREF=\"http://127.0.0.1:8765/$n.html\">Example $n</A>"; done
echo '</DL><p>'
} > bookmarks.html
bookmark-cleaner() { "$ROOT/target/release/bookmark-cleaner" "$@"; }
