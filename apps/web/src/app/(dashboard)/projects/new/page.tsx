import { PageHeader } from "@/components/dashboard/page-header";
import { ProjectForm } from "./project-form";

export default function NewProjectPage() {
  return <div className="flex flex-col gap-8"><PageHeader title="Create a project" description="Connect a GitHub repository to its workflows." /><ProjectForm /></div>;
}
