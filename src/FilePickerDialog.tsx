import { useState } from "react";

interface FilePickerDialogProps {
  rowLabel: string;
  availableFiles: string[];
  preSelected: string[];
  onConfirm: (selected: string[]) => void;
  onCancel: () => void;
}

export function FilePickerDialog({ rowLabel, availableFiles, preSelected, onConfirm, onCancel }: FilePickerDialogProps) {
  const [selected, setSelected] = useState<Set<string>>(new Set(preSelected));

  const toggle = (file: string) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(file)) next.delete(file);
      else next.add(file);
      return next;
    });
  };

  return (
    <div className="modal-overlay">
      <div className="modal-box">
        <h3>Chọn file Word tương ứng cho: {rowLabel}</h3>
        <div className="modal-list">
          {availableFiles.length === 0 && <p>Không có file Word nào trong thư mục.</p>}
          {availableFiles.map((f) => (
            <label key={f} className="modal-item">
              <input type="checkbox" checked={selected.has(f)} onChange={() => toggle(f)} />
              {f}
            </label>
          ))}
        </div>
        <div className="modal-actions">
          <button onClick={() => onConfirm(Array.from(selected))}>OK</button>
          <button onClick={onCancel}>Hủy</button>
        </div>
      </div>
    </div>
  );
}
