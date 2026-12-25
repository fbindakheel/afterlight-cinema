import { useQuery } from "@tanstack/react-query";
import { invitationLinks, native } from "../lib/bridge";
import { qc } from "../lib/state";
import { Button, Row, Section } from "../components/ui";
import { tr } from "../lib/i18n";

/** Which copy of Afterlight Windows opens invitations with. */
export function InvitationLinks() {
  const { data } = useQuery({ queryKey: ["settings", "links"], enabled: native, queryFn: () => invitationLinks() });
  if (!data) return null;
  const set = async (on: boolean) => qc.setQueryData(["settings", "links"], await invitationLinks(on));
  return <Section title={tr("Invitation links")}><Row title={data === "here" ? tr("This copy opens invitation links") : data === "another" ? tr("Another copy of Afterlight opens invitation links") : tr("Nothing opens invitation links")} note={tr("Clicking an invitation in a browser or a chat opens Afterlight, which asks before joining. Pasting one always works.")}>{data === "here" ? <Button onClick={() => void set(false)}>{tr("Turn off")}</Button> : <Button onClick={() => void set(true)}>{tr("Use this copy")}</Button>}</Row></Section>;
}
