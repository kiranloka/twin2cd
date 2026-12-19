"use client";

import Link from "next/link";
import Image from "next/image";
import { usePathname } from "next/navigation";
import {
  Sidebar,
  SidebarContent,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
} from "@/components/ui/sidebar";
import { mainNav, resourcesNav, settingsNav } from "@/lib/navigation";
import { cn } from "@/lib/utils";

function NavGroup({
  label,
  items,
}: {
  label: string;
  items: typeof mainNav;
}) {
  const pathname = usePathname();

  return (
    <SidebarGroup>
      <SidebarGroupLabel>{label}</SidebarGroupLabel>
      <SidebarGroupContent>
        <SidebarMenu>
          {items.map((item) => {
            const active =
              item.href === "/"
                ? pathname === "/"
                : pathname.startsWith(item.href);
            const Icon = item.icon;
            return (
              <SidebarMenuItem key={item.href}>
                <SidebarMenuButton
                  render={<Link href={item.href} />}
                  isActive={active}
                  className={cn(
                    "h-9 font-medium text-[13px]",
                    active && "bg-foreground text-background hover:bg-foreground/90 hover:text-background",
                  )}
                >
                  <Icon />
                  <span>{item.title}</span>
                </SidebarMenuButton>
              </SidebarMenuItem>
            );
          })}
        </SidebarMenu>
      </SidebarGroupContent>
    </SidebarGroup>
  );
}

export function AppSidebar() {
  return (
    <Sidebar collapsible="none" variant="sidebar" className="h-auto min-h-svh border-r border-sidebar-border">
      <SidebarHeader className="h-[110px] shrink-0 border-b border-sidebar-border p-0">
        <div className="grid h-full w-full place-items-center bg-sidebar">
          <div className="relative aspect-[3/2] w-1/2 overflow-hidden">
            <Image
              src="/forge-logo.png"
              alt="Forge"
              fill
              sizes="128px"
              className="scale-[1.25] object-contain dark:invert"
              priority
            />
          </div>
        </div>
      </SidebarHeader>
      <SidebarContent>
        <div className="pt-3" />
        <NavGroup label="Platform" items={mainNav} />
        <NavGroup label="Resources" items={resourcesNav} />
        <NavGroup label="Settings" items={settingsNav} />
      </SidebarContent>
    </Sidebar>
  );
}
