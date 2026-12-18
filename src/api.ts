import { invoke } from "@tauri-apps/api/core";
import type {
  BankCount,
  BlueprintGrid,
  CoverInfo,
  EssayColumnIndices,
  EssayStructureRow,
  EssayMappingInput,
  ExamRowRequest,
  ExamStructureRow,
  ExportSummary,
  McqColumnIndices,
} from "./types";

export const api = {
  pickFolder: () => invoke<string | null>("pick_folder"),
  pickOpenFile: (extension: string) => invoke<string | null>("pick_open_file", { extension }),
  pickSaveFile: (defaultName: string, extension: string) =>
    invoke<string | null>("pick_save_file", { defaultName, extension }),

  findBlueprintFile: (folder: string) => invoke<string | null>("find_blueprint_file", { folder }),
  readBlueprint: (folder: string) => invoke<BlueprintGrid>("read_blueprint", { folder }),
  resolveMcqColumns: (headers: string[]) => invoke<McqColumnIndices>("resolve_mcq_columns", { headers }),
  resolveEssayColumns: (headers: string[]) => invoke<EssayColumnIndices>("resolve_essay_columns", { headers }),
  listDetailFileNames: (folder: string) => invoke<string[]>("list_detail_file_names", { folder }),
  findSingleCsvFile: (folder: string) => invoke<string | null>("find_single_csv_file", { folder }),
  normalizeUid: (uid: string) => invoke<string>("normalize_uid", { uid }),
  computeBankCounts: (folder: string) => invoke<Record<string, BankCount>>("compute_bank_counts", { folder }),

  exportExamWord: (folder: string, requests: ExamRowRequest[], outputPath: string, cover: CoverInfo) =>
    invoke<ExportSummary>("export_exam_word", { folder, requests, outputPath, cover }),
  exportExamStructureCsv: (path: string, rows: ExamStructureRow[], cover: CoverInfo) =>
    invoke<void>("export_exam_structure_csv", { path, rows, cover }),
  importExamStructureCsv: (path: string) =>
    invoke<{ rows: ExamStructureRow[]; cover: CoverInfo }>("import_exam_structure_csv", { path }),

  exportEssayStructureCsv: (path: string, rows: EssayStructureRow[], cover: CoverInfo) =>
    invoke<void>("export_essay_structure_csv", { path, rows, cover }),
  importEssayStructureCsv: (path: string) =>
    invoke<{ rows: EssayStructureRow[]; cover: CoverInfo }>("import_essay_structure_csv", { path }),

  essayBuildAndExportWord: (folder: string, mappings: EssayMappingInput[], outputPath: string) =>
    invoke<ExportSummary>("essay_build_and_export_word", { folder, mappings, outputPath }),
  essayExportPaper: (outputPath: string, cover: CoverInfo) =>
    invoke<ExportSummary>("essay_export_paper", { outputPath, cover }),
  essayResetDraw: () => invoke<void>("essay_reset_draw"),
};
