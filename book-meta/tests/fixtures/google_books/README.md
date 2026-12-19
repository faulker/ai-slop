# Google Books response fixtures

Hand-written stand-ins for Google Books `volumes` responses, used by `tests/google_books.rs` and
`tests/scan.rs` through a mock transport. No test calls the real API. They follow the documented
response shape ([Using the API](https://developers.google.com/books/docs/v1/using),
[Volumes reference](https://developers.google.com/books/docs/v1/reference/volumes)) rather than being
captured from live traffic: `{ totalItems, items?: [ { id, volumeInfo: { title, subtitle?, authors?,
publisher?, publishedDate?, description?, industryIdentifiers?, language? } } ] }`, with `items`
absent when nothing matches, and `{ "error": { "code", "message" } }` for failures.

| File | Used for |
|------|----------|
| isbn_hound.json | ISBN lookup: one full volume (publisher, date, description, both ISBNs, language) |
| search_hound.json | Title + author search: the right Hound volume first, a graphic novel second |
| search_hound_graphic.json | Search hits that are a different book (graphic novel by another author, no ISBN match) |
| search_orchard.json | A book Hardcover does not have |
| empty.json | No hits (no `items` key) |
| error_quota.json | HTTP 429 style error body |
