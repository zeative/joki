import { useState } from "react";
import type { Look } from "../../src/api";
import { t } from "./i18n";
import { Part } from "./Part";
import type { Shown } from "./runs";

/** What came out of a run: a picture, a sheet of paper, or a part that can be turned. */
export function Made({ made, look, big }: { made: NonNullable<Shown["made"]>; look: Look; big?: boolean }) {
  const { picture, width, height, alt, paper, part, file, name } = made;
  /** The part takes the place of its picture as soon as it can be drawn. */
  const [solid, setSolid] = useState(false);
  return (
    <figure className="made" data-paper={paper || undefined} data-big={big || undefined} style={big ? { aspectRatio: `${width} / ${height}` } : undefined}>
      <img src={picture} width={width} height={height} alt={alt} loading="lazy" hidden={solid} />
      {part && <Part src={part} name={alt} color={look.a} onReady={() => setSolid(true)} />}
      {file && name && <a className="original" href={file} download={name}>{t("File aslinya", "The real file")}, {name.split(".").pop()!.toUpperCase()}</a>}
    </figure>
  );
}
