import { PageHeader } from "@/components/dashboard/page-header";
import { forgeGet, type ForgeProject } from "@/lib/forge-api";
import { SecretManager } from "./secret-manager";

export const metadata = { title: "Secrets" };
export default async function SecretsPage() {
  const projects = await forgeGet<ForgeProject[]>("projects");
  return <div className="flex flex-col gap-8"><PageHeader title="Secrets" description="Store credentials for project workflows." /><SecretManager projects={projects} /></div>;
}
