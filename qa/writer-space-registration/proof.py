
"""Run: python -B qa/writer-space-registration/proof.py"""
from dataclasses import replace
from math import asin, atan2, degrees, radians, sqrt
from unittest import TestCase, main

from registration import (IDENTITY, Epoch, Observation, Pair, Pose, SensorIdentity, UpperArmReference, compose, score_arm,
                          error, inverse, mul, norm, register, rotation, scale, sub, transpose, vec)

EXPECTED = Pose((.63, -.38, 1.21), mul(rotation(1, .52), rotation(0, -.26)))
BASE = 910_000_000_000


def setup(hand):
    side = "L" if hand == "left" else "R"
    epoch = Epoch("probe-1", 17, 43, "nyades_pulse_elbow", "NYADES-PULSE-ELBOW-"+side, hand)
    x = -1 if hand == "left" else 1
    positions = [(.24*x, 1.36, -.23), (.45*x, 1.41, -.21), (.31*x, 1.62, -.46),
                 (.19*x, 1.35, -.55), (.48*x, 1.57, -.42), (.22*x, 1.25, -.40)]
    pairs = []
    for i, p in enumerate(positions):
        raw = Pose(p, mul(rotation(0, .22+i*.13), rotation(2, -.38+i*.16)))
        t = BASE+i*20_000_000
        # Compose through the modelled runtime independently of register's hypotheses:
        standing = compose(EXPECTED, raw)
        a = Observation(epoch, i+1, t, "writer", "authenticated_write_echo", raw)
        b = Observation(epoch, i+1, t+500_000, "standing", "independent_same_reference_observer", standing)
        pairs.append(Pair(a, b))
    return epoch, pairs[:4], pairs[4:]


class Proof(TestCase):
    def test_both_hands_recover_noncommuting_rotation_and_metre_translation(self):
        for hand in ("left", "right"):
            epoch, fit, blind = setup(hand)
            registered = register(epoch, fit, blind)
            dm, dr = error(registered.writer_to_standing, EXPECTED)
            self.assertLess(dm, 1.e-10)
            self.assertLess(dr, 1.e-6)
            self.assertLess(registered.independent_max[0], 1.e-10)
            for pair in blind:
                raw = pair.writer.pose
                observed = pair.observed.pose
                self.assertLess(error(registered.project(raw, epoch), observed)[0], 1.e-10)
                self.assertGreater(error(compose(inverse(EXPECTED), raw), observed)[0], .2)
                self.assertGreater(error(compose(EXPECTED, observed), observed)[0], .2)

    def test_geometry_and_estimator_residual_are_independent(self):
        epoch, fit, blind = setup("left")
        r = register(epoch, fit, blind)
        self.assertLess(r.independent_max[0], 1.e-10)
        pair = blind[0]
        bad_arm = compose(pair.writer.pose, Pose((.08, 0, 0), rotation(0, radians(22))))
        dm, dr = error(r.project(bad_arm, epoch), pair.observed.pose)
        self.assertAlmostEqual(dm, .08, places=9)
        self.assertAlmostEqual(degrees(dr), 22, places=7)
        b = replace(pair.observed, pose=compose(pair.observed.pose, Pose((.08, 0, 0), IDENTITY)))
        with self.assertRaisesRegex(ValueError, "independent holdout"):
            register(epoch, fit, [Pair(pair.writer, b), blind[1]])

    def test_reject_incomplete_nonindependent_or_discontinuous_witnesses(self):
        epoch, fit, blind = setup("right")
        p = blind[0]
        for field in ("runtime", "universe", "origin", "writer", "reference", "hand"):
            override = {"runtime": "r2", "universe": 18, "origin": 44,
                        "writer": "hmd", "reference": "VIVE-WAIST", "hand": "left"}[field]
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "binding"):
                register(epoch, fit, [replace(p, observed=replace(p.observed, epoch=replace(epoch, **{field: override}))), blind[1]])
        for mutation in (
            replace(p.observed, source="controller_raw"),
            replace(p.observed, space="raw"),
            replace(p.observed, capture=p.writer.capture+30),
            replace(p.observed, qpc_ns=p.writer.qpc_ns+2_000_001),
            replace(p.observed, qpc_ns=0),
            replace(p.observed, pose=Pose(p.observed.pose.p, ((-1., 0., 0.), (0., 1., 0.), (0., 0., 1.)))),
            replace(p.observed, pose=Pose((float("nan"), 0., 0.), IDENTITY)),
        ):
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                register(epoch, fit, [Pair(p.writer, mutation), blind[1]])
        for a, b in ((fit, []), (fit[:1], blind), (fit, [fit[1],blind[1]]), ([fit[0]]*4, blind)):
            with self.assertRaises(ValueError):
                register(epoch, a, b)
        r = register(epoch, fit, blind)
        with self.assertRaises(ValueError):
            r.project(p.writer.pose, replace(epoch, origin=epoch.origin+1))

    def test_opposite_controller_is_ground_truth_only_not_an_estimator_input(self):
        epoch, fit, blind = setup("right")
        verified = register(epoch, fit, blind)
        hold = blind[0]
        right = SensorIdentity("CONTROLLER-R", "lighthouse-input-device-11")
        left = SensorIdentity("CONTROLLER-L", "lighthouse-input-device-12")
        head = SensorIdentity("HMD", "lighthouse-input-device-21")
        wrist = SensorIdentity("WATCH", "wear-engine-device-04")
        extra = SensorIdentity("EXTRA", "lighthouse-input-device-13")
        mount = Pose((.04, -.01, .02), rotation(1, .18))
        truth = replace(hold.observed, source="independent_upper_arm_optical",
                        pose=compose(hold.observed.pose, inverse(mount)))
        reference = UpperArmReference(left, truth, mount)
        model = replace(hold.writer, source="model_upper_arm")
        d, q = score_arm(verified, model, reference, [right, head, wrist])
        self.assertLess(d, 1.e-10)
        self.assertLess(q, 1.e-6)
        for leak in (left, SensorIdentity("renamed-left", left.hardware_id),
                     SensorIdentity(left.serial, "wrong-id-for-same-serial")):
            with self.subTest(leak=leak), self.assertRaisesRegex(ValueError, "reference is also an estimator input"):
                score_arm(verified, model, reference, [right, head, wrist, leak])
        # A two-controller estimator can use only a truly separate optical reference.
        other = replace(reference, sensor=extra)
        self.assertLess(score_arm(verified, model, other, [right, left, head, wrist])[0], 1.e-10)
        with self.assertRaises(ValueError):
            score_arm(verified, model, replace(reference, tracked=replace(truth, capture=hold.writer.capture+1)), [right, head, wrist])
        with self.assertRaises(ValueError):
            score_arm(verified, model, replace(reference, sensor=SensorIdentity(epoch.reference, "virtual-echo")), [right, head, wrist])

    def test_straight_arm_identical_distal_pose_can_hide_upper_arm_roll(self):
        shoulder = (0., 1.40, 0.)
        records = []
        for angle in (0., radians(45.84)):
            upper = Pose(shoulder, rotation(0, angle))
            elbow = compose(upper, Pose((.31, 0., 0.), rotation(0, -angle)))
            wrist = compose(elbow, Pose((.26, 0., 0.), IDENTITY))
            records.append((upper, wrist))
        self.assertLess(error(records[0][1], records[1][1])[0], 1.e-12)
        self.assertLess(error(records[0][1], records[1][1])[1], 1.e-6)
        self.assertAlmostEqual(degrees(error(records[0][0], records[1][0])[1]), 45.84, places=8)


    def test_static_wrist_imu_cannot_observe_above_elbow_position(self):
        wrist = (.50, 0., 0.)
        x, z = .2785, .065
        y = -sqrt(.31**2-x*x-z*z)
        elbows = [(x, y, side*z) for side in (-1, 1)]
        observations = []
        targets = []
        for e in elbows:
            forearm = scale(sub(wrist, e), 1/.26)
            self.assertAlmostEqual(norm(e), .31)
            self.assertAlmostEqual(norm(sub(wrist, e)), .26)
            watch_r = mul(rotation(1, atan2(-forearm[2], forearm[0])), rotation(2, asin(forearm[1])))
            self.assertLess(norm(sub(vec(watch_r, (1., 0., 0.)), forearm)), 1.e-10)
            accel = vec(transpose(watch_r), (0., -1., 0.))
            observations.append((Pose(wrist, IDENTITY), accel, (0., 0., 0.)))
            targets.append(scale(e, 1-.05/.31))
        self.assertEqual(observations[0][0], observations[1][0])
        self.assertEqual(observations[0][2], observations[1][2])
        self.assertLess(norm(sub(observations[0][1], observations[1][1])), 1.e-12)
        self.assertAlmostEqual(norm(sub(targets[0], targets[1])), .109032258064516, places=12)


if __name__ == "__main__":
    result = main(verbosity=2, exit=False).result
    if not result.wasSuccessful():
        raise SystemExit(1)
    for side in ("left", "right"):
        key, fit, heldout = setup(side)
        r = register(key, fit, heldout)
        print(f"{side}: held-out geometry residual {1000*r.independent_max[0]:.9f} mm, "
              f"{degrees(r.independent_max[1]):.9f} degrees (synthetic)")
    print("Geometry is not accuracy: an independent synthetic model error remains 8 cm / 22 degrees.")
    print("Counterexamples: identical distal pose at 45.84 degrees of different upper-arm roll; "
          "static wrist observations hide 10.90 cm of different upper-arm target position.")
