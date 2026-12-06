import type { ReactNode } from "react";

export interface ColumnDef {
  key: string;
  header: string;
  width?: number;
  colorClass?: "yellow" | "orange" | "red";
  render: (rowIndex: number) => ReactNode;
}

interface DataGridProps {
  columns: ColumnDef[];
  rowCount: number;
  fontSize: number;
}

export function DataGrid({ columns, rowCount, fontSize }: DataGridProps) {
  return (
    <div className="grid-scroll" style={{ fontSize }}>
      <table className="data-grid">
        <thead>
          <tr>
            {columns.map((c) => (
              <th key={c.key} style={c.width ? { width: c.width, minWidth: c.width } : undefined}>
                {c.header}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {Array.from({ length: rowCount }).map((_, rowIndex) => (
            <tr key={rowIndex} className={rowIndex % 2 === 1 ? "alt-row" : undefined}>
              {columns.map((c) => (
                <td
                  key={c.key}
                  className={c.colorClass ? `cell-${c.colorClass}` : undefined}
                  style={c.width ? { width: c.width, minWidth: c.width } : undefined}
                >
                  {c.render(rowIndex)}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
