import { read, utils } from "@e965/xlsx";

const maxRows = 200;
const maxColumns = 50;

export function workbook(data: ArrayBuffer) {
  // SheetJS also accepts plain text as CSV. Only accept packaged workbooks.
  if (new DataView(data).getUint32(0) !== 0x504b0304) throw new Error("Invalid workbook");
  const book = read(data, { sheetRows: maxRows, cellHTML: false, cellFormula: false });
  const names = book.SheetNames.filter((_, i) => !book.Workbook?.Sheets?.[i]?.Hidden);
  if (!names.length || names.some((name) => !book.Sheets[name]))
    throw new Error("Missing worksheet");
  return {
    names,
    sheet(name: string) {
      const sheet = book.Sheets[name];
      const ref = sheet["!fullref"] ?? sheet["!ref"];
      const end = ref ? utils.decode_range(ref).e : { r: -1, c: -1 };
      const rowCount = end.r + 1;
      const columnCount = end.c + 1;
      const columns = Array.from({ length: Math.min(columnCount, maxColumns) }, (_, c) =>
        utils.encode_col(c),
      );
      const rows = Array.from({ length: Math.min(rowCount, maxRows) }, (_, r) =>
        columns.map((column) => {
          const cell = sheet[column + (r + 1)];
          return cell ? utils.format_cell(cell) : "";
        }),
      );
      return { rowCount, columnCount, columns, rows };
    },
  };
}
