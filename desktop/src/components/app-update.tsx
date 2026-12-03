import { useEffect, useState } from "react";
import { ArrowDownToLine, LoaderCircle } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { api, message } from "@/lib/api";

/** How often a long-running app looks again (it often sits in the tray for days). */
const EVERY = 6 * 60 * 60 * 1000;

/**
 * The Update button: there only when GitHub has a newer version of the app. One click
 * downloads it, installs it and opens the new version. Looking is silent: offline, or with
 * GitHub out of reach, nothing shows.
 */
export function AppUpdate({ busy }: { busy: boolean }) {
  const [version, setVersion] = useState<string | null>(null);
  const [installing, setInstalling] = useState(false);
  const [percent, setPercent] = useState<number | null>(null);

  useEffect(() => {
    const look = () => api.updateCheck().then(setVersion).catch(() => {});
    void look();
    const timer = setInterval(look, EVERY);
    return () => clearInterval(timer);
  }, []);

  useEffect(() => {
    const off = api.onUpdateProgress(({ done, total }) => setPercent(total ? Math.floor((done / total) * 100) : null));
    return () => void off.then((f) => f());
  }, []);

  if (!version) return null;

  async function install() {
    if (installing) return;
    setInstalling(true);
    setPercent(0);
    try {
      // On success the app closes here and the new version opens.
      await api.updateInstall();
    } catch (e) {
      toast.error(`The update did not install: ${message(e)}`);
      setInstalling(false);
      setPercent(null);
    }
  }

  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button size="sm" className="h-7 shrink-0 gap-1.5 px-2.5 text-xs" disabled={installing || busy} onClick={install}>
          {installing ? <LoaderCircle className="size-3.5 animate-spin" /> : <ArrowDownToLine className="size-3.5" />}
          {installing ? (percent != null && percent < 100 ? `Updating ${percent}%` : "Installing…") : "Update"}
        </Button>
      </TooltipTrigger>
      <TooltipContent>
        {busy ? "Finish recording first" : `Version ${version} is ready: install it and restart 3Yiddish`}
      </TooltipContent>
    </Tooltip>
  );
}
