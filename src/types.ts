export interface BlueprintGrid {
  headers: string[];
  rows: string[][];
}

export interface McqColumnIndices {
  uid: number | null;
  easy: number | null;
  medium: number | null;
  hard: number | null;
  questions_in_exam: number | null;
  questions_to_compose: number | null;
}

export interface EssayColumnIndices {
  uid: number | null;
  expected_count: number | null;
}

export interface BankCount {
  easy: number;
  medium: number;
  hard: number;
}

export interface ExamRowRequest {
  uid: string;
  easy: number;
  medium: number;
  hard: number;
}

export interface ExportSummary {
  count: number;
  warnings: string[];
}

export interface ExamStructureRow {
  uid: string;
  easy: number;
  medium: number;
  hard: number;
}

export interface EssayStructureRow {
  uid: string;
  file_names: string[];
}

export interface EssayMappingInput {
  uid: string;
  expected_count: number;
  file_names: string[];
}

export interface CoverInfo {
  subject: string;
  class_info: string;
  duration_minutes: string;
  materials_note: string;
  approver: string;
}

export const DEFAULT_COVER_INFO: CoverInfo = {
  subject: "",
  class_info: "Hệ/Khóa:………………….., Mã lớp HP:………………….",
  duration_minutes: "90",
  materials_note: "SINH VIÊN ĐƯỢC SỬ DỤNG TÀI LIỆU",
  approver: "",
};
