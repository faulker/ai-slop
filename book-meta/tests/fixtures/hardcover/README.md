# Hardcover response fixtures

Hand-written stand-ins for Hardcover GraphQL responses, used by `tests/hardcover.rs` through a mock
transport. No test calls the real API, and no token was available when these were written, so they
are modeled on the documented schema rather than captured from live traffic.

Sources (the docs site returned 403 to automated fetches, so the pages were read from the docs repo,
[hardcoverapp/hardcover-docs](https://github.com/hardcoverapp/hardcover-docs), `src/content/docs/api/`):

- [Getting Started](https://docs.hardcover.app/api/getting-started/): endpoint, `authorization` header, rate limits (60/min, one request per top-level field), disabled `_like`/`_regex` operators, error codes.
- [Searching](https://docs.hardcover.app/api/guides/searching/): `search(query, query_type, per_page, page)` and its `ids` field.
- [Getting Book Details](https://docs.hardcover.app/api/guides/gettingbookdetails/): `books`/`editions` queries, `contributions { author { name } }`, `default_*_edition`, `publisher { name }`.
- Schema pages for [Books](https://docs.hardcover.app/api/graphql/schemas/books/), [Editions](https://docs.hardcover.app/api/graphql/schemas/editions/), [Book Series](https://docs.hardcover.app/api/graphql/schemas/bookseries/), [Series](https://docs.hardcover.app/api/graphql/schemas/series/), [Contributions](https://docs.hardcover.app/api/graphql/schemas/contributions/), [Languages](https://docs.hardcover.app/api/graphql/schemas/languages/).

Not confirmed by the docs (assumed):

- The exact JSON type of `search.ids` (strings vs numbers). The client accepts both; fixtures use both.
- The `contribution` value for plain authors. The client keeps contributions whose role is null or "Author".
- The standard GraphQL/Hasura `{"errors": [{"message", "extensions"}]}` shape in `graphql_errors.json`.
- Book data itself (ids, positions, ISBNs, descriptions) is illustrative, not copied from Hardcover.

| File | Query |
| --- | --- |
| `editions_isbn_hound.json` | `editions(where: {isbn_13: {_eq: ...}})` with `book { ... }` |
| `editions_empty.json` | ISBN lookup with no hits |
| `search_*.json` | `search(...) { ids }` |
| `books_*.json` | `books(where: {id: {_in: ...}})` with default editions, returned out of search order |
| `graphql_errors.json` | validation error response |

- `editions_isbn_hound_book_subtitle.json`: same edition, but the parent book has the subtitle "the Ultimate Collection" (seen live on Hardcover, Dec 2026). The edition title must win for ISBN matches.
