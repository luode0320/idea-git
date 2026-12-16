import type { TodoItem } from "@/platform/todo";

export interface TodoReviewFile {
  path: string;
  text: string;
  items: TodoItem[];
  open(item: TodoItem, focus: boolean): Promise<void>;
}

export interface TodoReviewSkippedFile {
  path: string;
  reason: string;
  detail?: string;
}

export interface TodoReview {
  kind: "pending" | "committed";
  subject: string;
  files: readonly TodoReviewFile[];
  skipped: readonly TodoReviewSkippedFile[];
}

export function showTodoReview(_review: TodoReview): boolean {
  return false;
}
