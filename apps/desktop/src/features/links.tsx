import { useQuery } from "@tanstack/react-query";
import { invitationLinks, native } from "../lib/bridge";
import { qc } from "../lib/state";
import { Button, Row, Section } from "../components/ui";

/** Which copy of Afterlight Windows opens invitations with. */
export function InvitationLinks() {
  const { data } = useQuery({ queryKey: ["settings", "links"], enabled: native, queryFn: () => invitationLinks() });
  if (!data) return null;
  const set = async (on: boolean) => qc.setQueryData(["settings", "links"], await invitationLinks(on));
  return <Section title="Invitation links"><Row title={data === "here" ? "This copy opens invitation links" : data === "another" ? "Another copy of Afterlight opens invitation links" : "Nothing opens invitation links"} note="Clicking an invitation in a browser or a chat opens Afterlight, which asks before joining. Pasting one always works.">{data === "here" ? <Button onClick={() => void set(false)}>Turn off</Button> : <Button onClick={() => void set(true)}>Use this copy</Button>}</Row></Section>;
}
