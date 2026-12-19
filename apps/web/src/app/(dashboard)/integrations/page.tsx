import { PageHeader } from "@/components/dashboard/page-header";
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
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Badge } from "@/components/ui/badge";
import { forgeGet } from "@/lib/forge-api";

export const metadata = { title: "Integrations" };

type WebhookDelivery = { delivery_id: string; event: string; received_at: string; outcome: string; detail: string };

export default async function IntegrationsPage() {
  const deliveries = await forgeGet<WebhookDelivery[]>("webhooks/deliveries");
  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        title="Integrations"
        description="GitHub webhook deliveries and runner checkout information."
      />

      <Tabs defaultValue="webhooks">
        <TabsList>
          <TabsTrigger value="webhooks">GitHub webhooks</TabsTrigger>
          <TabsTrigger value="git-checkout">Git checkout</TabsTrigger>
        </TabsList>

        <TabsContent value="webhooks" className="mt-6 flex flex-col gap-6">
          <Card id="webhooks">
            <CardHeader>
              <CardTitle>Webhook endpoints</CardTitle>
              <CardDescription>
                Signed GitHub deliveries are deduplicated and push events queue matching project workflows.
              </CardDescription>
            </CardHeader>
            <CardContent className="flex flex-col gap-6">
              <p className="text-sm text-muted-foreground">
                Configure a GitHub webhook with JSON content and push events. Set the same webhook secret on GitHub and the Forge server.
              </p>
              <div className="space-y-2"><p className="text-sm font-medium">Production payload URL</p><code className="block break-all rounded-md border bg-muted/30 p-3 text-sm">https://twin2cd.reviate0.com/hooks/github</code></div>
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Event</TableHead>
                    <TableHead>Delivery ID</TableHead>
                    <TableHead>Result</TableHead>
                    <TableHead>Received</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {(deliveries ?? []).map((delivery) => (
                    <TableRow key={delivery.delivery_id}>
                      <TableCell><Badge variant="secondary" className="font-normal">{delivery.event}</Badge></TableCell>
                      <TableCell className="font-mono text-xs">{delivery.delivery_id}</TableCell>
                      <TableCell><span className="capitalize">{delivery.outcome}</span>{delivery.detail && <p className="text-xs text-muted-foreground">{delivery.detail}</p>}</TableCell>
                      <TableCell className="text-sm text-muted-foreground">
                        {new Date(Number(delivery.received_at) * 1000).toLocaleString()}
                      </TableCell>
                    </TableRow>
                  ))}
                  {deliveries?.length === 0 && <TableRow><TableCell colSpan={4} className="text-muted-foreground">No GitHub deliveries received.</TableCell></TableRow>}
                </TableBody>
              </Table>
              {deliveries === null && <p className="text-sm text-muted-foreground">Forge API is unavailable. Start both services with <code>pnpm dev</code> from the repository root, or set <code>FORGE_API_URL</code> and <code>FORGE_API_TOKEN</code> for your deployment.</p>}
            </CardContent>
          </Card>
        </TabsContent>

        <TabsContent value="git-checkout" className="mt-6 flex flex-col gap-6">
          <Card id="git-checkout">
            <CardHeader>
              <CardTitle>Git checkout defaults</CardTitle>
              <CardDescription>
                Runners check out the revision recorded on each run. Checkout settings
                are configured on the runner.
              </CardDescription>
            </CardHeader>
          </Card>
        </TabsContent>
      </Tabs>
    </div>
  );
}
