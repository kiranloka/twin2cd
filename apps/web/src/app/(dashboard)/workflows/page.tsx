import { PageHeader } from "@/components/dashboard/page-header";
import { WorkflowEditor } from "./workflow-editor";
import { forgeGet, type ForgeProject } from "@/lib/forge-api";

export const metadata = { title: "Workflows" };

export default async function WorkflowsPage({ searchParams }: { searchParams: Promise<{ project?: string; onboarding?: string }> }) {
  const params = await searchParams;
  const projects = await forgeGet<ForgeProject[]>("projects");
  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        title="Workflows"
        description="Edit Forgefile YAML, validate it with the controller, and inspect job dependencies."
      />
      <WorkflowEditor projects={projects} initialProject={params.project} onboarding={params.onboarding === "1"} />
    </div>
  );
}
