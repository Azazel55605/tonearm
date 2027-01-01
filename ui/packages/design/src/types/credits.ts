/** A credit as written in the file, independent of online match decisions. */
export interface TrackCredit {
  personId: string;
  name: string;
  role: string;
  detail: string | null;
  musicBrainzId: string | null;
}

export interface ArtistReference {
  id: string;
  name: string;
  type: string | null;
  country: string | null;
  area: string | null;
  beginArea?: string | null;
  disambiguation: string | null;
  begin: string | null;
  end: string | null;
  sourceUrl: string;
}

export interface PersonProfile extends ArtistReference {
  relationships: {
    type: string;
    artist: ArtistReference;
    direction: string | null;
    begin: string | null;
    end: string | null;
    attributes: string[];
  }[];
  links: { type: string; url: string }[];
}

export interface CreditedPerson {
  id: string;
  name: string;
  /** The tagged artist ID. A confirmed match lives in profile.id. */
  musicBrainzId: string | null;
  status: "local" | "tagged" | "selected" | "review" | "ignored" | "missing";
}

export interface PersonDetails extends CreditedPerson {
  updatedAt?: number | null;
  profile: PersonProfile | null;
}
