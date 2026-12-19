use std::{
    cell::{Ref, RefMut},
    marker::PhantomData,
};

use crate::{Component, Entity, World, storage::Storage};

pub trait Query {
    type Guard<'w>;
    type Item<'a>;

    fn lock(world: &World) -> Self::Guard<'_>;

    fn candidates<'a>(guard: &'a Self::Guard<'_>) -> Option<&'a [Entity]>;

    fn fetch<'a>(guard: &'a mut Self::Guard<'_>, entity: Entity) -> Option<Self::Item<'a>>;
}

impl<T: Component> Query for &T {
    type Guard<'w> = Option<Ref<'w, Storage<T>>>;
    type Item<'a> = &'a T;

    fn lock(world: &World) -> Self::Guard<'_> {
        world.read()
    }

    fn candidates<'a>(guard: &'a Self::Guard<'_>) -> Option<&'a [Entity]> {
        Some(guard.as_ref().map_or(&[], |storage| &storage.entities))
    }

    fn fetch<'a>(guard: &'a mut Self::Guard<'_>, entity: Entity) -> Option<&'a T> {
        guard.as_ref()?.get(entity)
    }
}

impl<T: Component> Query for &mut T {
    type Guard<'w> = Option<RefMut<'w, Storage<T>>>;
    type Item<'a> = &'a mut T;

    fn lock(world: &World) -> Self::Guard<'_> {
        world.write()
    }

    fn candidates<'a>(guard: &'a Self::Guard<'_>) -> Option<&'a [Entity]> {
        Some(guard.as_ref().map_or(&[], |storage| &storage.entities))
    }

    fn fetch<'a>(guard: &'a mut Self::Guard<'_>, entity: Entity) -> Option<&'a mut T> {
        guard.as_mut()?.get_mut(entity)
    }
}

impl<Q: Query> Query for Option<Q> {
    type Guard<'w> = Q::Guard<'w>;
    type Item<'a> = Option<Q::Item<'a>>;

    fn lock(world: &World) -> Self::Guard<'_> {
        Q::lock(world)
    }

    fn candidates<'a>(_: &'a Self::Guard<'_>) -> Option<&'a [Entity]> {
        None
    }

    fn fetch<'a>(guard: &'a mut Self::Guard<'_>, entity: Entity) -> Option<Self::Item<'a>> {
        Some(Q::fetch(guard, entity))
    }
}

pub struct Without<T>(PhantomData<T>);

impl<T: Component> Query for Without<T> {
    type Guard<'w> = Option<Ref<'w, Storage<T>>>;
    type Item<'a> = ();

    fn lock(world: &World) -> Self::Guard<'_> {
        world.read()
    }

    fn candidates<'a>(_: &'a Self::Guard<'_>) -> Option<&'a [Entity]> {
        None
    }

    fn fetch(guard: &mut Self::Guard<'_>, entity: Entity) -> Option<()> {
        match guard {
            Some(storage) if storage.get(entity).is_some() => None,
            _ => Some(()),
        }
    }
}

macro_rules! query {
    ($($name:ident)*) => {
        #[allow(non_snake_case)]
        impl<$($name: Query),*> Query for ($($name,)*) {
            type Guard<'w> = ($($name::Guard<'w>,)*);
            type Item<'a> = ($($name::Item<'a>,)*);

            fn lock(world: &World) -> Self::Guard<'_> {
                ($($name::lock(world),)*)
            }

            fn candidates<'a>(guard: &'a Self::Guard<'_>) -> Option<&'a [Entity]> {
                let ($($name,)*) = guard;
                [$($name::candidates($name)),*]
                    .into_iter()
                    .flatten()
                    .min_by_key(|entities| entities.len())
            }

            fn fetch<'a>(guard: &'a mut Self::Guard<'_>, entity: Entity) -> Option<Self::Item<'a>> {
                let ($($name,)*) = guard;
                Some(($($name::fetch($name, entity)?,)*))
            }
        }
    };
}

query!(A);
query!(A B);
query!(A B C);
query!(A B C D);
query!(A B C D E);
query!(A B C D E F);
query!(A B C D E F G);
query!(A B C D E F G H);
