import { PageHeader } from "@/components/dashboard/page-header";
import { Button } from "@/components/ui/button";
import Link from "next/link";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { forgeGet, type ForgeProject } from "@/lib/forge-api";

export const metadata = { title: "Projects" };

export default async function ProjectsPage() {
  const projects = await forgeGet<ForgeProject[]>("projects");
  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        title="Projects"
        description="Connect repositories, set default branches, and scope workflows."
        actions={<Button render={<Link href="/projects/new" />}>New project</Button>}
      />
      <Card>
        <CardHeader>
          <CardTitle>All projects</CardTitle>
          <CardDescription>
            Each project owns workflows, secrets, and integration settings.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Name</TableHead>
                <TableHead>Repository</TableHead>
                <TableHead>Branch</TableHead>
                <TableHead className="text-right">Workflows</TableHead>
                <TableHead>Last run</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {(projects ?? []).map((project) => (
                <TableRow key={project.id}>
                  <TableCell className="font-medium"><Link className="underline-offset-4 hover:underline" href={`/workflows?project=${encodeURIComponent(project.id)}`}>{project.name}</Link></TableCell>
                  <TableCell className="font-mono text-xs text-muted-foreground">
                    {project.repository}
                  </TableCell>
                  <TableCell>{project.default_branch}</TableCell>
                  <TableCell className="text-right tabular-nums">{project.workflow_count}</TableCell>
                  <TableCell className="text-muted-foreground text-sm">{project.last_run_at ? new Date(project.last_run_at * 1000).toLocaleString() : "No runs yet"}</TableCell>
                </TableRow>
              ))}
              {projects?.length === 0 && <TableRow><TableCell colSpan={5} className="text-muted-foreground">No projects yet.</TableCell></TableRow>}
              {projects === null && <TableRow><TableCell colSpan={5} className="text-muted-foreground">Forge API is unavailable. Start both services with <code>pnpm dev</code> from the repository root, or set <code>FORGE_API_URL</code> and <code>FORGE_API_TOKEN</code> for your deployment.</TableCell></TableRow>}
            </TableBody>
          </Table>
        </CardContent>
      </Card>
    </div>
  );
}
