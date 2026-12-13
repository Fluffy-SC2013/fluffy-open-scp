export const projectTasks = [
  "assets", "vanilla_variant", "numeric_tuning", "picture_filter", "camera", "map", "map_resources", "road", "code", "gameplay",
] as const;
export type ProjectTask = (typeof projectTasks)[number];
export function isProjectTask(value: string): value is ProjectTask {
  return (projectTasks as readonly string[]).includes(value);
}
export interface ProjectFormFields {
  name: string;
  groupId?: number;
  description?: string;
  author?: string;
  modType?: string;
  status: string;
}
