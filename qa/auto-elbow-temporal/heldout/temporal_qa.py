"""Independent, preregistered Lee v19632046 held-out QA; no native/VR interface."""
from __future__ import annotations

import argparse
from collections import Counter
import contextlib
from dataclasses import dataclass
import hashlib
import io
import json
from pathlib import Path
import re
import subprocess
import sys

import numpy as np

P = Path(__file__).resolve().parent
LAB = P.parent / 'Nyades Pulse - Elbow Real Motion QA'
HELPERS = {
    'fetch_study.py': '3b79101193df92bec2392b5533bf31905d4fbeb894d7e1b7b390a24046ad54e1',
    'mat_v5.py': '74c67f1e7003735d034e1aab8ceb8e455accc3efaaf84902ccc6cb4776938524',
    'score.py': 'fb380655d7412c220a70a6cb53b81814e456c45e269f22566ecfefd822b9f211',
}
TRIALS = ('Weight_Shift_1', 'Squat_Jump_1')
SUBJECTS = (2, 3)
STATUS = {0: 'unavailable', 1: 'prior_only', 2: 'ambiguous', 3: 'identified', 4: 'stale'}
MODELS = ('rc27', 'no_d3', 'hybrid')
HEAD = ('RFHD', 'LFHD', 'RBHD', 'LBHD')
DT_MS = 10
ACC_SCALE = 1024 / 9.80665
GYR_SCALE = 256
UNSAFE_M = .05

# Pin the read-only, local archive/schema helpers before importing them.
sys.dont_write_bytecode = True


def sha(data):
    return hashlib.sha256(data).hexdigest()


def checked_sha(path, expected):
    got = sha(path.read_bytes())
    if not re.fullmatch(r'[0-9a-f]{64}', expected) or got != expected:
        raise ValueError(f'freeze SHA-256 mismatch: {path.name}')
    return got


for name, expected in HELPERS.items():
    checked_sha(LAB / name, expected)
sys.path.insert(0, str(LAB))
import fetch_study
import mat_v5
from score import coords, good, mag, rotation, unit, vec


@dataclass(frozen=True)
class Inputs:
    pose: np.ndarray
    optical: np.ndarray
    waist: np.ndarray
    waist_valid: np.ndarray
    counts: np.ndarray
    imu: np.ndarray


@dataclass(frozen=True)
class Output:
    points: np.ndarray
    status: np.ndarray
    width_m: np.ndarray
    oldest_age_ms: np.ndarray


@dataclass(frozen=True)
class Truth:
    elbow: np.ndarray
    shoulder: np.ndarray
    valid: np.ndarray


@dataclass(frozen=True)
class Evaluation:
    eligible: np.ndarray
    optical: np.ndarray
    waist_valid: np.ndarray
    imu: np.ndarray
    available: np.ndarray
    error_m: np.ndarray
    ref_shoulder_angle_deg: np.ndarray
    status: np.ndarray
    width_m: np.ndarray
    oldest_age_ms: np.ndarray


def select_subjects(table, subjects):
    pool = sorted({s for s in subjects if s >= 2})
    if any((s, t) not in table for s in pool for t in TRIALS):
        raise ValueError('incomplete official cohort metadata')
    out = tuple(s for s in pool if all(table[s, t] == (0, 0) for t in TRIALS))[:2]
    if len(out) != 2:
        raise ValueError('not enough zero-dropout held-out participants')
    return out


def predictor_paths(side):
    return ({('Marker', name) for name in HEAD}
            | {('IMU', side + 'HA', k)
               for k in ('IMUPos', 'IMURot', 'Marker1', 'Marker2', 'Marker3')}
            | {('IMU', 'PV', 'IMUPos')}
            | {('IMU', side + 'FA', k) for k in ('Acc', 'Gyro')})


def truth_paths(side):
    return {('Marker', side + 'ELBL'), ('Marker', side + 'ELBM'),
            ('Segment', side + 'UA', 'ProxEndPos')}


def read_fields(data, wanted):
    # The parser only materializes exactly these numeric arrays. Decode truth
    # separately, strictly after both per-side processes have exited.
    old = mat_v5.WANTED
    mat_v5.WANTED = wanted
    try:
        with contextlib.redirect_stdout(io.StringIO()):
            mat, _ = mat_v5.unpack(data)
    finally:
        mat_v5.WANTED = old
    if not wanted <= mat.keys() or mat.keys() - wanted - mat_v5.TIME:
        raise ValueError('unexpected MAT field set')
    frames = {mat[k].shape[-1] for k in wanted}
    if len(frames) != 1 or next(iter(frames)) < 2:
        raise ValueError('MAT inputs do not share the expected clock')
    n = next(iter(frames))
    checked = []
    for key in sorted(mat.keys() & mat_v5.TIME):
        t = np.asarray(mat[key], dtype=float).reshape(-1)
        if len(t) == n:
            if not np.all(np.isfinite(t)) or not np.allclose(np.diff(t), .01, rtol=0., atol=1e-8):
                raise ValueError(f'incompatible published 100 Hz clock: {key}')
            checked.append('.'.join(key))
    return mat, checked


def encode_imu(acc, gyr):
    with np.errstate(over='ignore', invalid='ignore'):
        values = np.column_stack((np.rint(acc * ACC_SCALE), np.rint(gyr * GYR_SCALE)))
        valid = good(values) & np.all(np.abs(values) < 32767, axis=1) & (mag(acc) > 1e-9)
    return np.where(valid[:, None], values, 0).astype(np.int16), valid


def prepare(mat, side):
    def marker(name):
        return coords(vec(mat, f'Marker.{name}'))

    top = [marker(name) for name in HEAD]
    head = (top[0] + top[1]) / 2
    right = unit((top[0] + top[2]) - (top[1] + top[3]))
    fw0 = head - (top[2] + top[3]) / 2
    forward = unit(fw0 - np.sum(right * fw0, axis=1)[:, None] * right)
    hand = coords(vec(mat, f'IMU.{side}HA.IMUPos'))
    q = rotation(mat, f'IMU.{side}HA.IMURot')
    up = unit(coords(q[:, :, 2]))
    xyz = [coords(vec(mat, f'IMU.{side}HA.Marker{i}')) for i in range(1, 4)]
    relation = np.cross(xyz[1] - xyz[0], xyz[2] - xyz[0])
    finite_q = good(q)
    orient = np.zeros(len(q), dtype=bool)
    qr = q[finite_q]
    orient[finite_q] = ((np.linalg.norm(qr.swapaxes(1, 2) @ qr - np.eye(3), axis=(1, 2)) <= .04)
                        & (np.abs(np.linalg.det(qr) - 1.) < .03))
    pose = np.column_stack((head, hand, right, forward, up))
    optical = good(pose) & orient & (mag(relation) > 1e-6) & (mag(hand) > 1e-8)
    for xyz_i in top + xyz:
        optical &= good(xyz_i) & (mag(xyz_i) > 1e-8)
    waist = coords(vec(mat, 'IMU.PV.IMUPos'))
    waist_valid = good(waist) & (mag(waist) > 1e-8)
    counts, imu = encode_imu(vec(mat, f'IMU.{side}FA.Acc'), vec(mat, f'IMU.{side}FA.Gyro'))
    return Inputs(pose, optical, waist, waist_valid, counts, imu)


def prepare_truth(mat, side):
    a = coords(vec(mat, f'Marker.{side}ELBL'))
    b = coords(vec(mat, f'Marker.{side}ELBM'))
    valid = good(a) & good(b) & (mag(a) > 1e-8) & (mag(b) > 1e-8) & (mag(a - b) > .009)
    return Truth((a + b) / 2, coords(vec(mat, f'Segment.{side}UA.ProxEndPos')), valid)


def serialize(data):
    n = len(data.pose)
    if (data.pose.shape != (n, 15) or data.waist.shape != (n, 3) or data.counts.shape != (n, 6)
            or any(x.shape != (n,) for x in (data.optical, data.waist_valid, data.imu))):
        raise ValueError('invalid synchronized input array shapes')
    xyz = np.column_stack((np.where(data.optical[:, None], data.pose, 0.),
                           np.where(data.waist_valid[:, None], data.waist, 0.)))
    counts = np.where(data.imu[:, None], data.counts, 0)
    if not np.all(np.isfinite(xyz)) or not np.issubdtype(counts.dtype, np.integer):
        raise ValueError('invalid finite pose/encoded counts')
    if np.any(np.abs(counts.astype(np.int64)) >= 32767):
        raise ValueError('counts overflow wire bounds')
    lines = []
    for i in range(n):
        flags = (i * DT_MS, int(data.optical[i]), int(data.waist_valid[i]), int(data.imu[i]))
        lines.append(' '.join((*map(str, flags), *(format(x, '.17g') for x in xyz[i]),
                               *map(str, counts[i]))))
    return '\n'.join(lines) + '\n'


def parse_output(output, n, statuses=STATUS):
    lines = output.splitlines()
    if len(lines) != n:
        raise ValueError('replay did not preserve all synchronized frames')
    points = np.full((n, 3, 3), np.nan)
    names = []
    details = np.full((n, 2), np.nan)
    for i, line in enumerate(lines):
        columns = line.split()
        if len(columns) != 13:
            raise ValueError(f'replay row {i}: invalid 13-field wire format')
        try:
            if int(columns[0]) != i * DT_MS:
                raise ValueError('shifted or duplicate timestamp')
            q = np.array([float(x) for x in columns[1:10]]).reshape((3, 3))
            if not (np.isfinite(q).all(axis=1) | np.isnan(q).all(axis=1)).all():
                raise ValueError('partial NaN or infinite point')
            status = statuses[int(columns[10])]
            metrics = np.array([float(x) for x in columns[11:13]])
            if not (np.isnan(metrics) | (np.isfinite(metrics) & (metrics >= 0.))).all():
                raise ValueError('invalid width or age')
            if status == 'identified' and (not np.isfinite(q[2]).all() or not np.isfinite(metrics).all()):
                raise ValueError('identified requires a point and finite diagnostics')
            if status in ('prior_only', 'stale') and not np.array_equal(q[2], q[1], equal_nan=True):
                raise ValueError('fallback must equal no-D3 estimate')
            if status == 'unavailable' and np.isfinite(q[2]).all():
                raise ValueError('unavailable hybrid reported a point')
        except (ValueError, KeyError) as err:
            raise ValueError(f'replay row {i}: invalid contract ({err})') from None
        points[i] = q
        names.append(status)
        details[i] = metrics
    return Output(points, np.array(names), details[:, 0], details[:, 1])


def call(command, inputs, statuses=STATUS):
    run = subprocess.run(command, input=serialize(inputs), encoding='ascii', capture_output=True,
                         check=True, timeout=180, cwd=P)
    out = parse_output(run.stdout, len(inputs.pose), statuses)
    if np.isfinite(out.points[~inputs.optical]).any():
        raise ValueError('runner returned a point without current independent head/hand optics')
    return out


def row_angle(a, b):
    with np.errstate(invalid='ignore'):
        cs = np.sum(unit(a) * unit(b), axis=-1)
        return np.degrees(np.arccos(np.clip(cs, -1., 1.)))


def evaluate(inputs, estimate, ref):
    if len(inputs.pose) != len(ref.elbow):
        raise ValueError('predictor and reference frame counts disagree')
    available = np.isfinite(estimate.points).all(axis=2)
    eligible = inputs.optical & ref.valid
    error = mag(estimate.points - ref.elbow[:, None, :])
    axis_ref = ref.elbow - ref.shoulder
    axis_pred = estimate.points - ref.shoulder[:, None, :]
    # Scoring-only direction measured from true shoulder, not the model's
    # internal shoulder axis (not carried by the frozen wire protocol).
    angles = row_angle(axis_pred, axis_ref[:, None, :])
    angles[(~good(ref.shoulder)) | (mag(ref.shoulder) <= 1e-8) | (mag(axis_ref) <= .05)] = np.nan
    return Evaluation(eligible, inputs.optical, inputs.waist_valid, inputs.imu, available,
                      error, angles, estimate.status, estimate.width_m, estimate.oldest_age_ms)


def pct(n, d):
    return round(100. * int(n) / int(d), 6) if d else None


def distribution(a):
    a = np.asarray(a)
    a = a[np.isfinite(a)]
    if not len(a):
        return {'n': 0, 'p50': None, 'p95': None}
    p50, p95 = np.percentile(a, [50, 95], method='linear')
    return {'n': int(len(a)), 'p50': round(float(p50), 6), 'p95': round(float(p95), 6)}


def summarize(ev):
    eligible = ev.eligible
    n = int(eligible.sum())
    counts = {}
    for i, mode in enumerate(MODELS):
        mask = eligible & ev.available[:, i]
        count = int(mask.sum())
        counts[mode] = {'frames': count, 'coverage_pct': pct(count, n),
                        'error_cm_unmatched': distribution(ev.error_m[mask, i] * 100)}
    matches = {}
    match_groups = {'rc27_vs_no_d3': (0, 1), 'no_d3_vs_hybrid': (1, 2),
                    'rc27_vs_hybrid': (0, 2), 'all_three': (0, 1, 2)}
    for label, ix in match_groups.items():
        mask = eligible & ev.available[:, ix].all(axis=1)
        count = int(mask.sum())
        metrics = {'frames': count, 'coverage_pct': pct(count, n),
                   'error_cm': {MODELS[i]: distribution(ev.error_m[mask, i] * 100) for i in ix},
                   'angle_from_true_shoulder_deg': {MODELS[i]: distribution(ev.ref_shoulder_angle_deg[mask, i])
                                                    for i in ix}}
        if len(ix) == 2:
            delta = ev.error_m[mask, ix[1]] - ev.error_m[mask, ix[0]]
            metrics['second_minus_first_cm'] = distribution(delta * 100)
            metrics['second_better_pct'] = pct((delta < 0.).sum(), count)
        matches[label] = metrics
    identified = eligible & (ev.status == 'identified')
    stat_count = int(identified.sum())
    unsafe = int(np.sum(identified & (ev.error_m[:, 2] > UNSAFE_M)))
    matched_identified = identified & ev.available.all(axis=1)
    status_all = Counter(ev.status.tolist())
    status_eligible = Counter(ev.status[eligible].tolist())
    report = {
        'total_frames': len(eligible), 'eligible_frames': n, 'eligible_seconds': n / 100,
        'eligible_pct_of_all': pct(n, len(eligible)),
        'eligible_waist_frames': int((eligible & ev.waist_valid).sum()),
        'eligible_imu_frames': int((eligible & ev.imu).sum()),
        'status_all': {k: status_all[k] for k in STATUS.values()},
        'status_eligible': {k: status_eligible[k] for k in STATUS.values()},
        'coverage': counts, 'matched': matches,
        'identified': {
            'frames': stat_count, 'coverage_pct': pct(stat_count, n),
            'unsafe_gt_5_cm_frames': unsafe, 'unsafe_gt_5_cm_pct_of_identified': pct(unsafe, stat_count),
            'unsafe_gt_5_cm_pct_of_eligible': pct(unsafe, n),
            'same_identified_frames_error_cm': {name: distribution(ev.error_m[matched_identified, i] * 100)
                                               for i, name in enumerate(MODELS)},
        },
        'diagnostics': {},
    }
    for name in STATUS.values():
        mask = eligible & (ev.status == name)
        report['diagnostics'][name] = {
            'candidate_diameter_upper_bound_cm': distribution(ev.width_m[mask] * 100),
            'oldest_supporting_age_ms': distribution(ev.oldest_age_ms[mask]),
        }
    return report


def combine(items):
    return Evaluation(*(np.concatenate([getattr(ev, field) for ev in items])
                        for field in Evaluation.__dataclass_fields__))


def pinned_selection(subjects):
    return {
        'record': fetch_study.RECID, 'official_xlsx_md5': fetch_study.OFFICIAL_MD5_XLSX,
        'rule': 'first two subject IDs >=2 with zero RFA and LFA dropout on both ordered trials',
        'trials': list(TRIALS),
        'subjects': [{'id': f'S{s:02d}', 'zip_expected_bytes': fetch_study.OFFICIAL_SIZE[s],
                      'dropout_RFA_LFA': {t: [0, 0] for t in TRIALS}} for s in subjects],
    }


def select():
    tab = fetch_study.dropout_table()
    selected = select_subjects(tab, fetch_study.OFFICIAL_SIZE)
    if selected != SUBJECTS:
        raise ValueError('official metadata does not match cohort already preregistered')
    print(json.dumps(pinned_selection(selected), indent=2, allow_nan=False))


def bulk(exe, expected):
    # Do not open the held-out ZIP/MAT when the runner is missing/unfrozen.
    runner = checked_sha(exe, expected)
    agg = P / 'aggregate-heldout.json'
    if agg.exists():
        raise FileExistsError('aggregate already exists; do not overwrite the held-out report')
    cohort = json.loads((P / 'preregistration.json').read_text(encoding='utf-8'))
    if cohort != pinned_selection(SUBJECTS):
        raise ValueError('preregistered cohort document differs from the frozen design')
    tab = fetch_study.dropout_table()
    if select_subjects(tab, fetch_study.OFFICIAL_SIZE) != SUBJECTS:
        raise ValueError('official dropout selection changed')
    cases = []
    pooled = []
    old_trials = fetch_study.TRIALS
    try:
        fetch_study.TRIALS = TRIALS
        for subject in SUBJECTS:
            reader, archive = fetch_study.open_archive(subject)
            with reader, archive:
                for trial in TRIALS:
                    info = archive.getinfo(f'S{subject:02d}/S{subject:02d}_{trial}.mat')
                    # ZIP member is limited/CRC-checked by the frozen helper.
                    with contextlib.redirect_stdout(io.StringIO()):
                        data = fetch_study.member(reader, archive, subject, trial)
                    src_sha = sha(data)
                    predictors, checked_clock = read_fields(data, predictor_paths('R') | predictor_paths('L'))
                    prepared = {s: prepare(predictors, s) for s in ('R', 'L')}
                    del predictors
                    outputs = {s: call([str(exe), s], prepared[s]) for s in ('R', 'L')}
                    truth, _ = read_fields(data, truth_paths('R') | truth_paths('L'))
                    del data
                    case = {'subject': f'S{subject:02d}', 'trial': trial, 'source_mat_sha256': src_sha,
                            'zip_member_crc32': f'{info.CRC:08x}', 'source_mat_bytes': info.file_size,
                            'source_compressed_bytes': info.compress_size, 'verified_clock_fields': checked_clock,
                            'arms': {}}
                    for side in ('R', 'L'):
                        ev = evaluate(prepared[side], outputs[side], prepare_truth(truth, side))
                        case['arms'][side] = summarize(ev)
                        pooled.append(ev)
                    del truth, prepared, outputs
                    cases.append(case)
    finally:
        fetch_study.TRIALS = old_trials
    checked_sha(exe, expected)
    report = {
        'protocol': 'held-out v1, no calibration or tuning on this set', 'data': cohort,
        'runner_sha256': runner, 'adapter_sha256': sha(Path(__file__).read_bytes()), 'helpers_sha256': HELPERS,
        'preregistration_sha256': sha((P / 'preregistration.json').read_bytes()),
        'protocol_readme_sha256': sha((P / 'README.md').read_bytes()),
        'native_tracker_validated': False, 'full_subject_zip_md5_verified': False,
        'selected_member_zip_crc_and_size_verified': True,
        'quantization': {'rate_hz': 100, 'counts_per_g': 1024, 'counts_per_rad_s': GYR_SCALE,
                         'these_are_D3_physical_scale': False},
        'pooled_arm_frames': summarize(combine(pooled)), 'cases': cases,
    }
    with agg.open('x', encoding='utf-8') as f:
        json.dump(report, f, indent=2, allow_nan=False)
        f.write('\n')
    print(json.dumps({'aggregate': agg.name, 'sha256': sha(agg.read_bytes()),
                      'pooled_arm_frames': report['pooled_arm_frames']}, allow_nan=False))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    cmd = parser.add_subparsers(dest='command', required=True)
    cmd.add_parser('select', help='verify only the official dropout XLSX; no motion members')
    cmd.add_parser('smoke', help='synthetic unit/subprocess checks only; no network or data')
    run = cmd.add_parser('run', help='held-out replay; requires exact frozen runner SHA-256')
    run.add_argument('--runner', type=Path, required=True)
    run.add_argument('--runner-sha256', required=True)
    args = parser.parse_args()
    if args.command == 'select':
        select()
    elif args.command == 'smoke':
        import unittest
        suite = unittest.defaultTestLoader.loadTestsFromName('test_temporal_qa')
        result = unittest.TextTestRunner(verbosity=2).run(suite)
        if not result.wasSuccessful():
            raise SystemExit(1)
    else:
        bulk(args.runner.resolve(strict=True), args.runner_sha256.lower())


if __name__ == '__main__':
    main()
