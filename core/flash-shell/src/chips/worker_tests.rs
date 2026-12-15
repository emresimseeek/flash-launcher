use super::*;

#[test]
fn a_tick_that_asks_for_nothing_reads_nothing() {
    let mut audio = Audio::new();
    let mut sampler = Sampler::new();
    assert_eq!(
        sensors(SensorAsk::default(), &mut audio, &mut sampler),
        SensorReadings::default()
    );
}

#[test]
fn only_the_newest_sensor_ask_of_a_burst_runs() {
    let first = SensorAsk {
        battery: true,
        audio: false,
        network: false,
    };
    let last = SensorAsk {
        battery: true,
        audio: true,
        network: true,
    };
    let jobs = vec![
        Job::Sensors(first),
        Job::Privacy,
        Job::Sensors(last),
        Job::Radios,
    ];
    assert_eq!(
        newest(jobs),
        vec![Job::Privacy, Job::Sensors(last), Job::Radios]
    );
}

#[test]
fn an_asked_battery_read_answers_even_without_a_battery() {
    let mut audio = Audio::new();
    let mut sampler = Sampler::new();
    let ask = SensorAsk {
        battery: true,
        audio: false,
        network: false,
    };
    let found = sensors(ask, &mut audio, &mut sampler);
    assert!(found.battery.is_some());
    assert!(found.volume.is_none());
    assert!(found.network.is_none());
}
