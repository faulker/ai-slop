# BookHeaven Server DB schema (as used by `book-meta sync`)

Checked December 2026 against:
- [BookHeaven.Core](https://github.com/BookHeaven/BookHeaven.Core) at `caf7f44400353304860996d967c2e3261b5cb09a` (entities, `DatabaseContext.cs`, and the EF Core migrations; the migrations live in Core, not in the Server repo)
- [BookHeaven.Server](https://github.com/BookHeaven/BookHeaven.Server) at `75efbc6d7066bca110c5aa5e23d4f8ed5949c791` (`Features/Files/Services/EbookFileLoader.cs`, `Program.cs`)

EF Core 11 with the SQLite provider (`BookHeaven.Core.csproj`).

## Location
`DependencyInjection.cs`: `Data Source=<DatabasePath>/BookHeaven.db`. The DB is created by `Database.Migrate()`; EF Core creates new SQLite DBs in WAL mode, so a running Server keeps `BookHeaven.db-wal` and `BookHeaven.db-shm` next to it.

## Tables used (`Migrations/DatabaseContextModelSnapshot.cs`)
| Table | Columns (all SQLite `TEXT` unless noted) |
|---|---|
| `Books` | `BookId` (PK), `Title`, `AuthorId` (FK Authors, nullable), `SeriesId` (FK Series, nullable), `SeriesIndex`, `Publisher`, `PublishedDate`, `Description`, `ISBN10`, `ISBN13`, `ASIN`, `UUID`, `Language`, `Format` (INTEGER, default 1), `FileHash` (NOT NULL, indexed), `UpdatedAt` (NOT NULL) |
| `Authors` | `AuthorId` (PK), `Name` (max 150), `Biography` (max 500), `ImageUrl` (max 250), `UpdatedAt` (NOT NULL) |
| `Series` | `SeriesId` (PK), `Name` (max 150). No `UpdatedAt`: `Series` does not derive from `BaseEntity`. |

Max lengths are EF annotations only; SQLite does not enforce them.

## Value formats (EF Core / Microsoft.Data.Sqlite conventions)
- **Guid**: TEXT, uppercase with hyphens (`3F2504E0-4F89-11D3-9A0C-0305E82C3301`). SQLite text comparison is case-sensitive, so new keys must be uppercase to join with EF's parameters.
- **decimal** (`SeriesIndex`): TEXT formatted `0.0###########################`, so 5 is `5.0`, 2.5 is `2.5`.
- **DateTime** (`PublishedDate`): TEXT `yyyy-MM-dd HH:mm:ss.FFFFFFF`, e.g. `2009-09-01 00:00:00`.
- **DateTimeOffset** (`UpdatedAt`): TEXT `yyyy-MM-dd HH:mm:ss.FFFFFFFzzz` (format spelled out in migration `20260322204944_AddBaseEntityWithSharedProperties.cs`).
- **Format** enum (`Enums/EbookFormat.cs`): `1` = Epub, `2` = Pdf.

## Behavior that sync mirrors
- `UpdatedAt` (`Entities/Base/BaseEntity.cs`) is set to `DateTimeOffset.Now` on every added or modified `Book`/`Author` in `DatabaseContext.SaveChangesAsync`.
- Import (`EbookFileLoader.cs`) looks up authors and series by name with `x.Name.ToUpper() == name.ToUpper()` (`Features/Authors/GetAuthor.cs`, `Features/BookSeries/GetSeries.cs`) and creates them when missing. No unique index on names.
- `FileHash` is a KOReader-style partial MD5 of the imported file (`Helpers/FileHelpers.cs`: 1024 bytes at offset 0, then at `1024 << (2*i)` for i = 0..10, lowercase hex). It is used only to skip re-imports.
- Book files and covers are stored by `BookId` (`Services/UrlBuilder.cs`): `<BooksPath>/<bookid>.epub|.pdf` and `<CoversPath>/<bookid>.jpg`, with the Guid in lowercase (`Guid.ToString()`). Sync never changes `BookId`, `Format`, or `FileHash`, so files and covers stay linked.
- Deleting a series sets `Books.SeriesId` to NULL; deleting an author is restricted. Sync never deletes rows.
