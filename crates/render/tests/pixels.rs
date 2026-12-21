use std::{
    f32::consts::{FRAC_PI_2, PI},
    sync::LazyLock,
};

use glam::{Affine3A, Mat4, Quat, Vec2, Vec3, Vec4};
use narcoleptic_assets::{Alpha, Assets, Image, Material, Mesh, MeshPart, Model, Texture, Vertex};
use narcoleptic_ecs::World;
use narcoleptic_render::{Area, Camera, Frame, Gpu, Offscreen, capture};
use narcoleptic_scene::{Environment, GlobalTransform, MeshRenderer, PointLight, Sun};

const SIZE: (u32, u32) = (300, 200);
const DARK: Environment = Environment {
    zenith: Vec3::ZERO,
    horizon: Vec3::ZERO,
    ground: Vec3::ZERO,
};

fn placed(transform: Mat4) -> GlobalTransform {
    let current = Affine3A::from_mat4(transform);
    GlobalTransform {
        previous: current,
        current,
        shift: None,
    }
}

fn square(center: Vec3, normal: Vec3, up: Vec3, size: f32) -> Mat4 {
    let right = up.cross(normal);
    Mat4::from_cols(
        (right * size).extend(0.0),
        (up * size).extend(0.0),
        (normal * size).extend(0.0),
        center.extend(1.0),
    )
}

#[derive(Default)]
struct Builder {
    model: Model,
    world: World,
}

impl Builder {
    fn add(&mut self, transform: Mat4, material: Material) {
        let corner = |x: f32, y: f32| Vertex {
            position: Vec3::new(x, y, 0.0),
            normal: Vec3::Z,
            uv: Vec2::new(x + 0.5, 0.5 - y),
        };
        let name = format!("Square {}", self.model.meshes.len());
        self.model.meshes.push(Mesh {
            name: name.clone(),
            parts: vec![MeshPart {
                vertices: vec![
                    corner(-0.5, -0.5),
                    corner(0.5, -0.5),
                    corner(0.5, 0.5),
                    corner(-0.5, 0.5),
                ],
                indices: vec![0, 1, 2, 0, 2, 3],
                material: self.model.materials.len(),
            }],
        });
        self.model.materials.push(material);
        let renderer = MeshRenderer {
            file: "squares".into(),
            mesh: name,
        };
        self.world.spawn((renderer, placed(transform)));
    }

    fn add_sun(&mut self, direction: Vec3, color: Vec3) {
        let turn = Quat::from_rotation_arc(Vec3::NEG_Z, direction.normalize());
        self.world
            .spawn((Sun { color, lux: 1.0 }, placed(Mat4::from_quat(turn))));
    }

    fn texture(&mut self, pixels: [[u8; 4]; 4]) -> Option<usize> {
        self.model.images.push(Image {
            width: 2,
            height: 2,
            pixels: pixels.concat(),
        });
        self.model.textures.push(Texture {
            image: self.model.images.len() - 1,
            pixelated: true,
            ..Default::default()
        });
        Some(self.model.textures.len() - 1)
    }
}

fn looking(position: Vec3, direction: Vec3) -> Camera {
    Camera {
        position,
        direction: direction.normalize(),
        up: Vec3::Y,
        fov_y: 1.2,
        near: 0.05,
    }
}

fn draw(scene: &Builder, frame: &Frame) -> Image {
    draw_sized(scene, frame, SIZE)
}

fn draw_sized(scene: &Builder, frame: &Frame, size: (u32, u32)) -> Image {
    static GPU: LazyLock<Gpu> = LazyLock::new(|| Gpu::headless().unwrap());
    let assets = Assets::new("");
    assets.add_model("squares", scene.model.clone());
    capture(&GPU, size, &assets, &scene.world, frame).unwrap()
}

fn at(image: &Image, camera: &Camera, point: Vec3) -> [u8; 3] {
    let aspect = SIZE.0 as f32 / SIZE.1 as f32;
    let clip = camera.view_proj(aspect).project_point3(point);
    assert!(
        clip.x.abs() < 1.0 && clip.y.abs() < 1.0,
        "{point} is off screen"
    );
    let x = (clip.x * 0.5 + 0.5) * SIZE.0 as f32;
    let y = (0.5 - clip.y * 0.5) * SIZE.1 as f32;
    let [r, g, b, _] = image.pixel(x as u32, y as u32);
    [r, g, b]
}

fn glowing(color: Vec3) -> Material {
    Material {
        base_color: Vec4::new(0.0, 0.0, 0.0, 1.0),
        roughness: 1.0,
        emissive: color * 683.0,
        ..Default::default()
    }
}

fn dark() -> Builder {
    let mut scene = Builder::default();
    scene.world.spawn((DARK,));
    scene
}

#[test]
fn sun_casts_shadows_near_and_far() {
    let mut scene = dark();
    let ground = square(Vec3::ZERO, Vec3::Y, Vec3::NEG_Z, 400.0);
    scene.add(ground, Material::default());
    let sun = Vec3::new(1.0, -1.0, 0.0);
    scene.add_sun(sun, Vec3::splat(3.0 * 683.0));
    let blockers = [3.0, 9.0, 30.0, 80.0].map(|distance| Vec3::new(0.0, 2.0, -distance));
    for center in blockers {
        let blocker = square(center, Vec3::Y, Vec3::NEG_Z, 3.0);
        scene.add(blocker, Material::default());
    }
    for center in blockers {
        let shadow = Vec3::new(2.0, 0.0, center.z);
        let camera = looking(
            shadow + Vec3::new(0.0, 8.0, 2.0),
            Vec3::new(0.0, -8.0, -2.0),
        );
        let start = Vec3::new(0.0, 6.0 - center.z * 0.5, 4.0);
        let far_camera = looking(start, shadow - start);
        for camera in [camera, far_camera] {
            let mut frame = Frame::new(camera);
            let image = draw(&scene, &frame);
            let [shaded, ..] = at(&image, &camera, shadow);
            let [lit, ..] = at(&image, &camera, shadow + Vec3::X * 2.5);
            assert!(shaded < 10 && lit > 150, "{center}: {shaded} {lit}");
            frame.sun_shadows = false;
            let [unshaded, ..] = at(&draw(&scene, &frame), &camera, shadow);
            assert!(unshaded > 150, "{center}: {unshaded}");
        }
    }
}

#[test]
fn point_lights_cast_shadows_in_every_direction() {
    let light = Vec3::new(5.0, -2.0, 1.0);
    for forward in [Vec3::X, Vec3::Y, Vec3::Z] {
        for forward in [forward, -forward] {
            for side in [
                forward.any_orthonormal_vector(),
                Vec3::new(forward.z, forward.x, forward.y),
                -Vec3::new(forward.y, forward.z, forward.x),
            ] {
                let mut scene = dark();
                let wall = square(light + forward * 3.0, -forward, side, 8.0);
                scene.add(wall, Material::default());
                let blocker = light + forward * 1.5 + side * 0.5;
                scene.add(square(blocker, -forward, side, 0.3), Material::default());
                let lamp = PointLight {
                    color: Vec3::ONE,
                    candela: 8000.0,
                    range: 50.0,
                };
                let place = placed(Mat4::from_translation(light));
                scene.world.spawn((lamp, place));
                let mut camera = looking(light + forward * 1.6, forward);
                camera.fov_y = 1.8;
                let image = draw(&scene, &Frame::new(camera));
                let wall = light + forward * 3.0;
                let [shaded, ..] = at(&image, &camera, wall + side);
                let [lit, ..] = at(&image, &camera, wall - side);
                assert!(shaded < 10 && lit > 100, "{forward} {side}: {shaded} {lit}");
            }
        }
    }
}

#[test]
fn normal_maps_tilt_the_surface_the_right_way() {
    for (texel, towards) in [
        ([128, 218, 218, 255], Vec3::Y),
        ([218, 128, 218, 255], Vec3::X),
    ] {
        for mirrored in [false, true] {
            let brightness = [towards, -towards].map(|side| {
                let mut scene = dark();
                let normal_texture = scene.texture([texel; 4]);
                let mut wall = square(Vec3::ZERO, Vec3::Z, Vec3::Y, 2.0);
                let mut light = side;
                if mirrored {
                    wall = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0)) * wall;
                    light.x = -light.x;
                }
                scene.add(
                    wall,
                    Material {
                        normal_texture,
                        roughness: 1.0,
                        ..Default::default()
                    },
                );
                scene.add_sun(-(light + Vec3::Z), Vec3::splat(1500.0));
                let camera = looking(Vec3::Z * 2.0, Vec3::NEG_Z);
                at(&draw(&scene, &Frame::new(camera)), &camera, Vec3::ZERO)[0]
            });
            assert!(
                brightness[0] > 100 && brightness[1] < 30,
                "{towards} mirrored {mirrored}: {brightness:?}"
            );
        }
    }
}

#[test]
fn textures_keep_their_colors_and_orientation() {
    let colors = [
        [200, 0, 0, 255],
        [0, 150, 0, 255],
        [0, 0, 180, 255],
        [90, 90, 90, 255],
    ];
    let mut scene = dark();
    let emissive_texture = scene.texture(colors);
    scene.add(
        square(Vec3::ZERO, Vec3::Z, Vec3::Y, 2.0),
        Material {
            emissive_texture,
            ..glowing(Vec3::ONE)
        },
    );
    let camera = looking(Vec3::Z * 2.0, Vec3::NEG_Z);
    let image = draw(&scene, &Frame::new(camera));
    let corners = [(-0.5, 0.5), (0.5, 0.5), (-0.5, -0.5), (0.5, -0.5)];
    for ((x, y), [r, g, b, _]) in corners.into_iter().zip(colors) {
        let seen = at(&image, &camera, Vec3::new(x, y, 0.0));
        for (seen, expected) in seen.into_iter().zip([r, g, b]) {
            assert!(seen.abs_diff(expected) < 25, "{seen} instead of {expected}");
        }
    }
}

#[test]
fn cutouts_and_glass_show_what_is_behind() {
    let camera = looking(Vec3::Z * 2.0, Vec3::NEG_Z);
    let see = |material: Material, texture: bool| {
        let mut scene = dark();
        let transparent_left = [
            [255, 255, 255, 0],
            [255, 255, 255, 255],
            [255, 255, 255, 0],
            [255, 255, 255, 255],
        ];
        let base_color_texture = texture.then(|| scene.texture(transparent_left)).flatten();
        scene.add(
            square(Vec3::ZERO, Vec3::Z, Vec3::Y, 2.0),
            Material {
                base_color_texture,
                ..material
            },
        );
        scene.add(
            square(Vec3::NEG_Z, Vec3::Z, Vec3::Y, 8.0),
            glowing(Vec3::new(0.0, 0.5, 0.0)),
        );
        let image = draw(&scene, &Frame::new(camera));
        [-0.5, 0.5].map(|x| at(&image, &camera, Vec3::new(x, 0.0, 0.0)))
    };
    let red = glowing(Vec3::new(0.5, 0.0, 0.0));

    let [left, right] = see(
        Material {
            alpha: Alpha::Mask(0.5),
            ..red.clone()
        },
        true,
    );
    assert!(left[1] > 150 && left[0] < 60, "cutout: {left:?}");
    assert!(right[0] > 150 && right[1] < 60, "solid: {right:?}");

    let mut glass = Material {
        alpha: Alpha::Blend,
        ..red.clone()
    };
    glass.base_color.w = 0.5;
    let [color, _] = see(glass, false);
    assert!(color[0] > 80 && color[1] > 80, "glass: {color:?}");

    let [color, _] = see(red, false);
    assert!(color[0] > 150 && color[1] < 60, "opaque: {color:?}");
}

#[test]
fn only_front_faces_are_drawn_unless_double_sided() {
    let camera = looking(Vec3::Z * 2.0, Vec3::NEG_Z);
    let visible = |transform: Mat4, double_sided: bool| {
        let mut scene = dark();
        scene.add(
            transform,
            Material {
                double_sided,
                ..glowing(Vec3::ONE)
            },
        );
        at(&draw(&scene, &Frame::new(camera)), &camera, Vec3::ZERO)[0] > 100
    };
    let mirror = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
    let turned = Mat4::from_rotation_y(PI);
    assert!(visible(Mat4::IDENTITY, false));
    assert!(!visible(turned, false));
    assert!(visible(turned, true));
    assert!(visible(mirror, false));
    assert!(!visible(mirror * turned, false));
}

#[test]
fn the_sun_lights_surfaces_by_angle() {
    let camera = looking(Vec3::Z * 2.0, Vec3::NEG_Z);
    let brightness = |degrees: f32| {
        let mut scene = dark();
        scene.add(
            square(Vec3::ZERO, Vec3::Z, Vec3::Y, 2.0),
            Material {
                roughness: 1.0,
                ..Default::default()
            },
        );
        scene.add_sun(
            Quat::from_rotation_x(degrees.to_radians()) * Vec3::NEG_Z,
            Vec3::splat(1500.0),
        );
        at(&draw(&scene, &Frame::new(camera)), &camera, Vec3::ZERO)[0]
    };
    let [head_on, slanted, behind] = [0.0, 60.0, 120.0].map(brightness);
    assert!(
        head_on > slanted && slanted > behind,
        "{head_on} {slanted} {behind}"
    );
    assert!(behind < 5);
}

#[test]
fn an_empty_scene_shows_the_sky_above_the_ground() {
    let camera = looking(Vec3::ZERO, Vec3::NEG_Z);
    let image = draw(&Builder::default(), &Frame::new(camera));
    let [top_red, _, top_blue, _] = image.pixel(150, 5);
    let [bottom_red, _, bottom_blue, _] = image.pixel(150, 195);
    assert!(top_blue > top_red, "the sky is blue");
    assert!(bottom_red > bottom_blue, "the ground is brown");
    for pitch in [FRAC_PI_2, -FRAC_PI_2] {
        let camera = looking(Vec3::ZERO, Quat::from_rotation_x(pitch) * Vec3::NEG_Z);
        draw(&Builder::default(), &Frame::new(camera));
    }
}

#[test]
fn moving_things_are_drawn_between_ticks() {
    let camera = looking(Vec3::Z * 4.0, Vec3::NEG_Z);
    let mut scene = dark();
    scene.add(Mat4::IDENTITY, glowing(Vec3::ONE));
    scene.world.each::<&mut GlobalTransform>(|_, transform| {
        transform.previous.translation.x = -1.5;
        transform.current.translation.x = 1.5;
    });
    for (alpha, x) in [(0.0, -1.5), (0.5, 0.0), (1.0, 1.5)] {
        let frame = Frame {
            alpha,
            ..Frame::new(camera)
        };
        let image = draw(&scene, &frame);
        for place in [-1.5, 0.0, 1.5] {
            let [red, ..] = at(&image, &camera, Vec3::X * place);
            assert_eq!(red > 100, place == x, "{alpha} at {place}: {red}");
        }
    }
}

#[test]
fn more_objects_than_fit_at_first_are_all_drawn() {
    let camera = looking(Vec3::Z * 10.0, Vec3::NEG_Z);
    let gpu = Gpu::headless().unwrap();
    let mut scene = dark();
    scene.add(Mat4::from_translation(Vec3::X * -6.0), glowing(Vec3::ONE));
    let renderer = MeshRenderer {
        file: "squares".into(),
        mesh: "Square 0".into(),
    };
    for _ in 0..200 {
        let hidden = placed(Mat4::from_translation(Vec3::Y * 1000.0));
        scene.world.spawn((renderer.clone(), hidden));
    }
    let last = placed(Mat4::from_translation(Vec3::X * 6.0));
    scene.world.spawn((renderer, last));
    let missing = MeshRenderer {
        file: "squares".into(),
        mesh: "No such mesh".into(),
    };
    scene.world.spawn((missing, placed(Mat4::IDENTITY)));
    let assets = Assets::new("");
    assets.add_model("squares", scene.model.clone());
    let image = capture(&gpu, SIZE, &assets, &scene.world, &Frame::new(camera)).unwrap();
    for (x, lit) in [(-6.0, true), (0.0, false), (6.0, true)] {
        assert_eq!(at(&image, &camera, Vec3::X * x)[0] > 100, lit, "{x}");
    }
}

#[test]
fn a_view_can_fill_only_part_of_the_window() {
    let mut scene = dark();
    let red = glowing(Vec3::X);
    scene.add(square(Vec3::NEG_Z * 2.0, Vec3::Z, Vec3::Y, 1.0), red);
    let camera = looking(Vec3::ZERO, Vec3::NEG_Z);
    let area = Area {
        x: 150,
        y: 100,
        width: 120,
        height: 80,
    };
    let frame = Frame {
        area: Some(area),
        ..Frame::new(camera)
    };
    let image = draw(&scene, &frame);
    let middle = image.pixel(area.x + area.width / 2, area.y + area.height / 2);
    assert!(middle[0] > 100, "{middle:?}");
    for (x, y) in [(75, 50), (140, 140), (210, 90), (280, 140), (210, 190)] {
        assert_eq!(image.pixel(x, y)[0], 0, "{x} {y}");
    }
    let small = draw_sized(&scene, &Frame::new(camera), (area.width, area.height));
    for y in 0..area.height {
        for x in 0..area.width {
            let (a, b) = (image.pixel(area.x + x, area.y + y), small.pixel(x, y));
            assert!(a[0].abs_diff(b[0]) <= 1, "{x} {y}: {a:?} {b:?}");
        }
    }
}

#[test]
fn the_grid_lies_on_the_ground_behind_what_stands_on_it() {
    let mut scene = dark();
    scene.add(square(Vec3::Y, Vec3::Z, Vec3::Y, 1.0), glowing(Vec3::Y));
    let camera = looking(Vec3::new(0.0, 2.0, 4.0), Vec3::new(0.0, -0.4, -1.0));
    let with = Frame {
        grid: true,
        ..Frame::new(camera)
    };
    let (plain, grid) = (draw(&scene, &Frame::new(camera)), draw(&scene, &with));
    let on_line = Vec3::new(1.0, 0.0, 0.5);
    let between = Vec3::new(0.5, 0.0, 1.5);
    let hidden = Vec3::new(0.0, 0.0, -3.0);
    assert!(at(&grid, &camera, on_line)[0] > at(&plain, &camera, on_line)[0] + 20);
    assert_eq!(at(&grid, &camera, between), at(&plain, &camera, between));
    assert_eq!(at(&grid, &camera, hidden), at(&plain, &camera, hidden));
}

#[test]
fn changed_models_are_drawn_anew() {
    let gpu = Gpu::headless().unwrap();
    let mut offscreen = Offscreen::new(&gpu, SIZE);
    let assets = Assets::new("");
    let camera = looking(Vec3::Z * 3.0, Vec3::NEG_Z);
    let mut colors = Vec::new();
    for color in [Vec3::X, Vec3::Y, Vec3::Z] {
        let mut scene = dark();
        let wall = square(Vec3::ZERO, Vec3::Z, Vec3::Y, 2.0);
        scene.add(wall, glowing(color));
        assets.add_model("squares", scene.model);
        for _ in 0..2 {
            offscreen
                .draw(&gpu, &assets, &scene.world, &Frame::new(camera))
                .unwrap();
        }
        let image = offscreen.read(&gpu).unwrap();
        colors.push(at(&image, &camera, Vec3::ZERO));
    }
    for (i, color) in colors.iter().enumerate() {
        let brightest = (0..3).max_by_key(|&channel| color[channel]).unwrap();
        assert!(brightest == i && color[i] > 150, "{colors:?}");
    }
}
