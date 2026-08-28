// Minimal test: confirms the server accepts queries and returns FlightData.
use arrow_flight::sql::{CommandStatementQuery, ProstMessageExt};
use arrow_flight::{FlightDescriptor, flight_service_client::FlightServiceClient};
use futures::StreamExt;
use prost::Message;
use tonic::Request;
use tonic::metadata::MetadataValue;
use tonic::transport::Endpoint;

fn request<T>(message: T, api_key: &str) -> Result<Request<T>, Box<dyn std::error::Error>> {
    let mut request = Request::new(message);
    request.metadata_mut().insert(
        "authorization",
        MetadataValue::try_from(format!("Bearer {api_key}"))?,
    );
    Ok(request)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let endpoint =
        std::env::var("FLIGHT_SQL_URL").unwrap_or_else(|_| "http://127.0.0.1:50051".to_string());
    let api_key = std::env::var("FLIGHT_API_KEY")?;
    if api_key.len() < 24 {
        return Err("FLIGHT_API_KEY must contain at least 24 characters".into());
    }
    let channel = Endpoint::new(endpoint)?.connect().await?;
    let mut client = FlightServiceClient::new(channel);

    let mut queries: Vec<String> = std::env::args().skip(1).collect();
    if queries.is_empty() {
        queries = vec![
            "SELECT count(*) FROM ducklake.main.loans".to_string(),
            "SELECT property_state, count(*) as cnt FROM ducklake.main.loans GROUP BY property_state ORDER BY cnt DESC LIMIT 5".to_string(),
        ];
    }

    for sql in queries {
        println!("SQL: {sql}");
        let query = CommandStatementQuery {
            query: sql,
            transaction_id: None,
        };
        let fd =
            FlightDescriptor::new_cmd(prost::bytes::Bytes::from(query.as_any().encode_to_vec()));
        let info = client
            .get_flight_info(request(fd, &api_key)?)
            .await?
            .into_inner();
        println!("  endpoints: {}", info.endpoint.len());

        for ep in &info.endpoint {
            if let Some(ticket) = &ep.ticket {
                let stream = client
                    .do_get(request(ticket.clone(), &api_key)?)
                    .await?
                    .into_inner();
                let msgs: Vec<_> = stream.collect().await;
                println!("  messages: {}", msgs.len());
                for (i, msg) in msgs.iter().enumerate() {
                    if let Ok(fd) = msg {
                        println!(
                            "    [{i}] header={}B body={}B",
                            fd.data_header.len(),
                            fd.data_body.len()
                        );
                    }
                }
            }
        }
    }

    println!("\nServer works!");
    Ok(())
}
