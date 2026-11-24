//! The animal on the launchpad: which coat, if any, and how large.

use serde::{Deserialize, Serialize};

/// Every coat the launchpad can draw, as `animal/coat`. Mirrors the shell's
/// `features/launchpad-pet/lib/coats.ts`.
pub const PET_COATS: &[&str] = &[
    "cat/grey-tabby",
    "cat/ginger",
    "cat/tuxedo",
    "cat/siamese",
    "cat/ragdoll",
    "cat/pallas",
    "dog/beagle",
    "dog/golden",
    "dog/spotty",
    "dog/corgi",
    "dog/shiba",
    "dog/shiba-black-tan",
    "dog/doberman",
    "fox/red",
    "fox/arctic",
    "fox/silver",
    "rabbit/grey",
    "rabbit/brown",
    "rabbit/snow",
    "duck/white",
    "duck/duckling",
    "duck/grey",
    "duck/mallard",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PetSize {
    Small,
    Large,
    #[default]
    #[serde(other)]
    Medium,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LaunchpadPet {
    /// One of [`PET_COATS`], or empty for no animal.
    #[serde(default)]
    pub coat: String,
    #[serde(default)]
    pub size: PetSize,
}

impl LaunchpadPet {
    /// The same pet, with an unknown coat turned off.
    #[must_use]
    pub fn sanitized(self) -> Self {
        if self.coat.is_empty() || PET_COATS.contains(&self.coat.as_str()) {
            self
        } else {
            Self {
                coat: String::new(),
                ..self
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_coat_is_kept_and_anything_else_turns_the_animal_off() {
        let siamese = LaunchpadPet {
            coat: "cat/siamese".into(),
            size: PetSize::Large,
        };
        assert_eq!(siamese.clone().sanitized(), siamese);
        for coat in [
            "cat/lion",
            "cat",
            "CAT/SIAMESE",
            " cat/siamese",
            "cat/siamese/x",
        ] {
            let pet = LaunchpadPet {
                coat: coat.into(),
                size: PetSize::Small,
            };
            assert_eq!(
                pet.sanitized(),
                LaunchpadPet {
                    coat: String::new(),
                    size: PetSize::Small
                },
                "{coat}"
            );
        }
        assert_eq!(LaunchpadPet::default().sanitized(), LaunchpadPet::default());
    }

    #[test]
    fn no_animal_at_medium_size_is_the_default() {
        let pet: LaunchpadPet = serde_json::from_str("{}").unwrap();
        assert_eq!(
            pet,
            LaunchpadPet {
                coat: String::new(),
                size: PetSize::Medium
            }
        );
    }

    #[test]
    fn a_size_this_build_does_not_know_reads_as_medium() {
        let pet: LaunchpadPet =
            serde_json::from_str(r#"{"coat":"fox/red","size":"huge"}"#).unwrap();
        assert_eq!(
            pet,
            LaunchpadPet {
                coat: "fox/red".into(),
                size: PetSize::Medium
            }
        );
        for (name, size) in [
            ("small", PetSize::Small),
            ("medium", PetSize::Medium),
            ("large", PetSize::Large),
        ] {
            assert_eq!(serde_json::to_string(&size).unwrap(), format!("\"{name}\""));
            assert_eq!(
                serde_json::from_str::<PetSize>(&format!("\"{name}\"")).unwrap(),
                size
            );
        }
    }

    #[test]
    fn every_coat_names_its_animal() {
        let animals = ["cat", "dog", "fox", "rabbit", "duck"];
        for coat in PET_COATS {
            let (animal, name) = coat.split_once('/').expect(coat);
            assert!(animals.contains(&animal) && !name.is_empty(), "{coat}");
        }
        let unique: std::collections::HashSet<_> = PET_COATS.iter().collect();
        assert_eq!(unique.len(), PET_COATS.len());
    }
}
