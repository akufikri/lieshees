"use client";

import type { ComponentProps } from "react";
import Link from "next/link";
import { cva, type VariantProps } from "class-variance-authority";
import { cn } from "@/lib/utils";

export function TextLink({
  href,
  className,
  children,
  ...props
}: ComponentProps<typeof Link>) {
  return (
    <Link
      href={href}
      className={cn(
        "inline-flex items-center gap-1 whitespace-nowrap text-[13px] font-semibold text-primary underline-offset-[3px] hover:underline",
        className,
      )}
      {...props}
    >
      {children}
    </Link>
  );
}

const linkButtonVariants = cva(
  "inline-flex items-center justify-center rounded-lg font-medium whitespace-nowrap transition-colors focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:outline-none",
  {
    variants: {
      variant: {
        default: "bg-primary text-primary-foreground hover:bg-primary/80",
        outline:
          "border border-border bg-background text-foreground hover:bg-muted",
        ghost: "text-foreground hover:bg-muted",
      },
      size: {
        default: "h-8 gap-1.5 px-2.5 text-sm",
        sm: "h-7 gap-1 px-2.5 text-xs",
        lg: "h-9 gap-1.5 px-3 text-sm",
      },
    },
    defaultVariants: { variant: "outline", size: "default" },
  },
);

export function ButtonLink({
  href,
  variant,
  size,
  className,
  children,
  ...props
}: ComponentProps<typeof Link> &
  VariantProps<typeof linkButtonVariants> & {
    variant?: "default" | "outline" | "ghost";
    size?: "default" | "sm" | "lg";
  }) {
  return (
    <Link
      href={href}
      className={cn(linkButtonVariants({ variant, size }), className)}
      {...props}
    >
      {children}
    </Link>
  );
}
